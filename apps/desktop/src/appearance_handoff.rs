//! Explicit local data-only ModeProfile exchange. No process lookup, shell,
//! URL, network transfer or browser session data is used by this boundary.
use super::*;
use browser_core::appearance_handoff::{
    export_mode_profile, palette_hex, parse_mode_profile, ModeOffer, EXPORTED_MODE_NAME,
    MAX_MODE_BYTES,
};
use std::{
    ffi::{c_void, OsString},
    io::{self, Read, Seek, SeekFrom, Write},
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Storage::FileSystem::{
        CreateFileW, GetDriveTypeW, GetFileInformationByHandle, GetFileInformationByHandleEx,
        GetFileType, GetFinalPathNameByHandleW, GetVolumeInformationByHandleW,
        SetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    },
    UI::Controls::Dialogs::*,
};

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "local appearance file rejected")
}
#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *mut u16,
}
#[repr(C)]
struct ObjectAttributes {
    length: u32,
    root_directory: HANDLE,
    object_name: *mut UnicodeString,
    attributes: u32,
    security_descriptor: *mut c_void,
    security_quality_of_service: *mut c_void,
}
#[repr(C)]
struct IoStatusBlock {
    status: isize,
    information: usize,
}
#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtCreateFile(
        handle: *mut HANDLE,
        access: u32,
        attributes: *mut ObjectAttributes,
        status: *mut IoStatusBlock,
        allocation: *mut i64,
        file_attributes: u32,
        share: u32,
        disposition: u32,
        options: u32,
        ea: *mut c_void,
        ea_length: u32,
    ) -> i32;
    fn NtSetInformationFile(
        handle: HANDLE,
        status: *mut IoStatusBlock,
        data: *mut c_void,
        length: u32,
        class: u32,
    ) -> i32;
}

struct ParentPin {
    handle: OwnedHandle,
    path: String,
    identity: (u32, u32, u32),
}
struct PinnedMode {
    file: File,
    parents: Vec<ParentPin>,
    path: String,
    info: BY_HANDLE_FILE_INFORMATION,
    offer: ModeOffer,
}

fn path_parts(path: &Path) -> io::Result<(&str, Vec<&str>)> {
    let path = path.to_str().ok_or_else(invalid)?;
    let bytes = path.as_bytes();
    if path.encode_utf16().count() > 1024
        || bytes.len() < 8
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || bytes[2] != b'\\'
        || !path.to_ascii_lowercase().ends_with(".json")
    {
        return Err(invalid());
    }
    let parts: Vec<_> = path[3..].split('\\').collect();
    for component in &parts {
        let stem = component
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        let reserved = matches!(
            stem.as_str(),
            "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
        ) || (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.chars().count() == 4
            && stem
                .chars()
                .last()
                .is_some_and(|c| "123456789¹²³".contains(c));
        if component.is_empty()
            || component.encode_utf16().count() > 255
            || *component == "."
            || *component == ".."
            || component.ends_with(['.', ' '])
            || reserved
            || component.chars().any(|c| {
                c.is_control() || matches!(c, ':' | '/' | '"' | '<' | '>' | '|' | '?' | '*')
            })
        {
            return Err(invalid());
        }
    }
    Ok((&path[..3], parts))
}
fn own_handle(raw: HANDLE) -> io::Result<OwnedHandle> {
    if raw.is_null() || raw == INVALID_HANDLE_VALUE {
        return Err(invalid());
    }
    // SAFETY: exactly one valid handle returned by our own open; owned once.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}
fn identity(info: &BY_HANDLE_FILE_INFORMATION) -> (u32, u32, u32) {
    (
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    )
}
fn size(info: &BY_HANDLE_FILE_INFORMATION) -> u64 {
    (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow)
}
fn inspect(
    handle: HANDLE,
    path: &str,
    directory: bool,
    volume: Option<u32>,
) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let expected = wide(&format!(r"\\?\{path}"));
    let mut resolved = vec![0u16; expected.len()];
    let len = unsafe {
        GetFinalPathNameByHandleW(handle, resolved.as_mut_ptr(), resolved.len() as u32, 0)
    } as usize;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // Exact case/path from the selected file. Refuse aliases, reparse, offline
    // and recall attributes, non-disk and mismatched volume/object types.
    let disallowed = 0x40 | 0x400 | 0x1000 | 0x40000 | 0x400000;
    if len != expected.len() - 1
        || resolved[..len] != expected[..len]
        || unsafe { GetFileType(handle) } != 1
        || unsafe { GetFileInformationByHandle(handle, &mut info) } == 0
        || volume.is_some_and(|v| v != info.dwVolumeSerialNumber)
        || info.nFileIndexHigh == 0 && info.nFileIndexLow == 0
        || info.dwFileAttributes & disallowed != 0
        || (info.dwFileAttributes & 0x10 != 0) != directory
    {
        return Err(invalid());
    }
    Ok(info)
}
fn unnamed_stream_only(handle: HANDLE, length: u64) -> bool {
    // Same-handle FILE_STREAM_INFO output, not a pathname enumeration. A
    // bounded buffer is sufficient for the one unnamed stream; more streams
    // or an insufficient buffer must fail closed.
    let mut buffer = [0u64; 32];
    if unsafe {
        GetFileInformationByHandleEx(
            handle,
            7,
            buffer.as_mut_ptr().cast(),
            std::mem::size_of_val(&buffer) as u32,
        )
    } == 0
    {
        return false;
    }
    let bytes = unsafe {
        std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), std::mem::size_of_val(&buffer))
    };
    let name_length = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    u32::from_le_bytes(bytes[..4].try_into().unwrap()) == 0
        && u64::from_le_bytes(bytes[8..16].try_into().unwrap()) == length
        && ((length == 0 && name_length == 0)
            || (name_length == 14 && bytes[24..38] == *b":\0:\0$\0D\0A\0T\0A\0"))
}
fn inspect_file(handle: HANDLE, path: &str, volume: u32) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let info = inspect(handle, path, false, Some(volume))?;
    if info.nNumberOfLinks != 1
        || !(2..=MAX_MODE_BYTES as u64).contains(&size(&info))
        || !unnamed_stream_only(handle, size(&info))
    {
        return Err(invalid());
    }
    Ok(info)
}
#[derive(Clone, Copy)]
enum RelativeOpen {
    Directory,
    ExportDirectory,
    ReadFile,
    CreateStage,
}
fn relative_open(
    parent: &OwnedHandle,
    component: &str,
    kind: RelativeOpen,
) -> (HANDLE, i32, IoStatusBlock) {
    let mut name = wide(component);
    let bytes = name.len() * 2;
    let mut unicode = UnicodeString {
        length: (bytes - 2) as u16,
        maximum_length: bytes as u16,
        buffer: name.as_mut_ptr(),
    };
    let mut attributes = ObjectAttributes {
        length: std::mem::size_of::<ObjectAttributes>() as u32,
        root_directory: parent.as_raw_handle(),
        object_name: &mut unicode,
        // OBJ_CASE_INSENSITIVE and OBJ_DONT_REPARSE, followed by exact
        // actual path check; never walk a substituted intermediate path.
        attributes: 0x1040,
        security_descriptor: std::ptr::null_mut(),
        security_quality_of_service: std::ptr::null_mut(),
    };
    let mut io = IoStatusBlock {
        status: 0,
        information: 0,
    };
    let mut raw = std::ptr::null_mut();
    // Access/share/disposition/options/attributes; FILE_CREATE is exclusive,
    // with DELETE for the same-handle rename and prepublication cleanup.
    let (access, share, disposition, options, file_attributes) = match kind {
        RelativeOpen::Directory => (0x001000a0, 3, 1, 0x00200021, 0),
        // FILE_ADD_FILE only on the exact selected output parent, never ancestors.
        RelativeOpen::ExportDirectory => (0x001000a2, 3, 1, 0x00200021, 0),
        RelativeOpen::ReadFile => (0x80100000, 1, 1, 0x00200060, 0),
        RelativeOpen::CreateStage => (0xc0110000, 0, 2, 0x00200060, 0x80),
    };
    let status = unsafe {
        NtCreateFile(
            &mut raw,
            access,
            &mut attributes,
            &mut io,
            std::ptr::null_mut(),
            file_attributes,
            share,
            disposition,
            options,
            std::ptr::null_mut(),
            0,
        )
    };
    (raw, status, io)
}
fn open_child(
    parent: &OwnedHandle,
    component: &str,
    kind: RelativeOpen,
) -> io::Result<OwnedHandle> {
    let (raw, status, io) = relative_open(parent, component, kind);
    let handle = own_handle(raw)?;
    if status != 0 || io.information != 1 {
        return Err(invalid());
    }
    Ok(handle)
}
fn recheck_parents(parents: &[ParentPin], volume: u32) -> io::Result<()> {
    for parent in parents {
        if identity(&inspect(
            parent.handle.as_raw_handle(),
            &parent.path,
            true,
            Some(volume),
        )?) != parent.identity
        {
            return Err(invalid());
        }
    }
    Ok(())
}
impl PinnedMode {
    fn recheck(&self) -> io::Result<()> {
        let volume = self.info.dwVolumeSerialNumber;
        recheck_parents(&self.parents, volume)?;
        let now = inspect_file(self.file.as_raw_handle(), &self.path, volume)?;
        if identity(&now) != identity(&self.info)
            || size(&now) != size(&self.info)
            || now.dwFileAttributes != self.info.dwFileAttributes
            || now.ftLastWriteTime.dwHighDateTime != self.info.ftLastWriteTime.dwHighDateTime
            || now.ftLastWriteTime.dwLowDateTime != self.info.ftLastWriteTime.dwLowDateTime
        {
            return Err(invalid());
        }
        Ok(())
    }
}

struct LocalModePath {
    parents: Vec<ParentPin>,
    leaf: String,
    path: String,
    volume: u32,
}
impl LocalModePath {
    fn parent(&self) -> &ParentPin {
        self.parents.last().expect("verified parent chain")
    }
    fn recheck(&self) -> io::Result<()> {
        recheck_parents(&self.parents, self.volume)
    }
    fn sibling(&self, leaf: &str) -> String {
        let parent = &self.parent().path;
        if parent.ends_with('\\') {
            format!("{parent}{leaf}")
        } else {
            format!("{parent}\\{leaf}")
        }
    }
}
fn pin_local_mode(path: &Path, for_export: bool) -> io::Result<LocalModePath> {
    if std::mem::size_of::<usize>() != 8 {
        return Err(invalid());
    }
    let (root, parts) = path_parts(path)?;
    let (leaf, directories) = parts.split_last().ok_or_else(invalid)?;
    // Do not request directory write rights on an entire volume root.
    if for_export && directories.is_empty() {
        return Err(invalid());
    }
    if unsafe { GetDriveTypeW(wide(root).as_ptr()) } != 3 {
        return Err(invalid());
    }
    // Start from the one fixed DOS volume root; then open every single child
    // component RELATIVE to still-held safe parent handles, never by full
    // pathname. Existing read/write sharing on directories avoids taking an
    // exclusive volume lock; there is no delete sharing or reparse traversal.
    let drive = own_handle(unsafe {
        CreateFileW(
            wide(&format!(r"\\?\{root}")).as_ptr(),
            0x001000a0,
            3,
            std::ptr::null(),
            3,
            0x02200000,
            std::ptr::null_mut(),
        )
    })?;
    let info = inspect(drive.as_raw_handle(), root, true, None)?;
    let volume = info.dwVolumeSerialNumber;
    let mut fs = [0u16; 32];
    let mut serial = 0;
    if unsafe {
        GetVolumeInformationByHandleW(
            drive.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            &mut serial,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            fs.as_mut_ptr(),
            fs.len() as u32,
        )
    } == 0
        || serial != volume
        || fs[..5] != [78, 84, 70, 83, 0]
    {
        return Err(invalid());
    }
    let mut parents = vec![ParentPin {
        handle: drive,
        path: root.into(),
        identity: identity(&info),
    }];
    let mut current = root.to_owned();
    for (i, component) in directories.iter().enumerate() {
        let parent = parents.last().ok_or_else(invalid)?;
        let observed = inspect(
            parent.handle.as_raw_handle(),
            &parent.path,
            true,
            Some(volume),
        )?;
        if identity(&observed) != parent.identity {
            return Err(invalid());
        }
        if i != 0 {
            current.push('\\');
        }
        current.push_str(component);
        let kind = if for_export && i + 1 == directories.len() {
            RelativeOpen::ExportDirectory
        } else {
            RelativeOpen::Directory
        };
        let handle = open_child(&parent.handle, component, kind)?;
        let info = inspect(handle.as_raw_handle(), &current, true, Some(volume))?;
        parents.push(ParentPin {
            handle,
            path: current.clone(),
            identity: identity(&info),
        });
    }
    recheck_parents(&parents, volume)?;
    Ok(LocalModePath {
        parents,
        leaf: (*leaf).to_owned(),
        path: path.to_str().ok_or_else(invalid)?.to_owned(),
        volume,
    })
}
fn read_local_mode(path: &Path) -> io::Result<PinnedMode> {
    let local = pin_local_mode(path, false)?;
    let handle = open_child(&local.parent().handle, &local.leaf, RelativeOpen::ReadFile)?;
    let info = inspect_file(handle.as_raw_handle(), &local.path, local.volume)?;
    let mut file = File::from(handle);
    let mut bytes = Vec::with_capacity(size(&info) as usize);
    (&mut file)
        .take((MAX_MODE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size(&info) {
        return Err(invalid());
    }
    let offer = parse_mode_profile(&bytes).ok_or_else(invalid)?;
    let selected = PinnedMode {
        file,
        parents: local.parents,
        path: local.path,
        info,
        offer,
    };
    selected.recheck()?;
    Ok(selected)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModePublication {
    Published,
    Collision,
    Failed,
    CleanupUnconfirmed,
    PublicationUnconfirmed,
}
fn mark_owned_stage_delete(handle: HANDLE) -> bool {
    // FileDispositionInfo, only for the exact exclusive FILE_CREATE handle
    // before confirmed rename. No path reopen or existing-object removal.
    let yes = 1i32;
    unsafe { SetFileInformationByHandle(handle, 4, (&yes as *const i32).cast(), 4) != 0 }
}
fn create_stage(parent: &OwnedHandle, leaf: &str) -> Result<File, ModePublication> {
    let (raw, status, io) = relative_open(parent, leaf, RelativeOpen::CreateStage);
    let handle = own_handle(raw).map_err(|_| ModePublication::Failed)?;
    if status == 0 && io.status == 0 && io.information == 2 {
        return Ok(File::from(handle));
    }
    // Information==FILE_CREATED with a successful (but unexpected) native
    // status is the only alternate case where we own a created file.
    if status >= 0 && io.information == 2 && !mark_owned_stage_delete(handle.as_raw_handle()) {
        return Err(ModePublication::CleanupUnconfirmed);
    }
    Err(ModePublication::Failed)
}
fn stage_info(
    file: &File,
    path: &str,
    volume: u32,
    length: u64,
) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let info = inspect(file.as_raw_handle(), path, false, Some(volume))?;
    if info.nNumberOfLinks != 1
        || info.dwFileAttributes & !(0x20 | 0x80) != 0
        || size(&info) != length
        || !unnamed_stream_only(file.as_raw_handle(), length)
    {
        return Err(invalid());
    }
    Ok(info)
}
fn verify_stage(
    file: &mut File,
    path: &str,
    volume: u32,
    expected: &[u8],
    original: (u32, u32, u32),
) -> io::Result<()> {
    if identity(&stage_info(file, path, volume, expected.len() as u64)?) != original {
        return Err(invalid());
    }
    file.seek(SeekFrom::Start(0))?;
    let mut read = Vec::with_capacity(expected.len() + 1);
    (&mut *file)
        .take((expected.len() + 1) as u64)
        .read_to_end(&mut read)?;
    if read != expected {
        return Err(invalid());
    }
    Ok(())
}
fn rename_new_leaf(file: &File, leaf: &str) -> (i32, isize) {
    // Native FILE_RENAME_INFORMATION x64, class 10. Bare validated basename
    // and RootDirectory=NULL mean same existing parent of this HANDLE (not
    // CWD), matching the tested NEXORA V46 owned-publication mechanism.
    // ReplaceIfExists=FALSE; no POSIX/replace flags, no full-path fallback.
    let name: Vec<u16> = leaf.encode_utf16().collect();
    let length = 24 + name.len() * 2;
    let mut words = vec![0u64; length.div_ceil(8)];
    let data =
        unsafe { std::slice::from_raw_parts_mut(words.as_mut_ptr().cast::<u8>(), words.len() * 8) };
    data[16..20].copy_from_slice(&((name.len() * 2) as u32).to_le_bytes());
    for (i, c) in name.iter().enumerate() {
        data[20 + i * 2..22 + i * 2].copy_from_slice(&c.to_le_bytes());
    }
    let mut io = IoStatusBlock {
        status: 0,
        information: 0,
    };
    let status = unsafe {
        NtSetInformationFile(
            file.as_raw_handle(),
            &mut io,
            words.as_mut_ptr().cast(),
            length as u32,
            10,
        )
    };
    (status, io.status)
}
static STAGE_SERIAL: AtomicU64 = AtomicU64::new(0);
fn publish_mode_new(
    destination: &LocalModePath,
    exact: &[u8],
    valid: impl Fn() -> bool,
) -> ModePublication {
    if !valid()
        || exact.len() > MAX_MODE_BYTES
        || parse_mode_profile(exact).is_none()
        || destination.recheck().is_err()
    {
        return ModePublication::Failed;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let leaf = format!(
        ".nexora-mode-{}-{nanos}-{}.tmp",
        std::process::id(),
        STAGE_SERIAL.fetch_add(1, Ordering::Relaxed)
    );
    let staging = destination.sibling(&leaf);
    if staging.encode_utf16().count() > 1024 {
        return ModePublication::Failed;
    }
    let mut file = match create_stage(&destination.parent().handle, &leaf) {
        Ok(file) => file,
        Err(result) => return result,
    };
    let mut renamed = false;
    let result = (|| -> io::Result<ModePublication> {
        let original = identity(&stage_info(&file, &staging, destination.volume, 0)?);
        file.write_all(exact)?;
        file.sync_all()?;
        verify_stage(&mut file, &staging, destination.volume, exact, original)?;
        destination.recheck()?;
        if !valid() {
            return Ok(ModePublication::Failed);
        }
        let (status, io_status) = rename_new_leaf(&file, &destination.leaf);
        // Nonnegative status is possibly published. Never remove the file
        // after any such outcome; even an uncertain result cannot be retried.
        renamed = status >= 0;
        if status == 0xc0000035u32 as i32 {
            return Ok(ModePublication::Collision);
        }
        if status < 0 {
            return Ok(ModePublication::Failed);
        }
        if status != 0 || io_status != 0 {
            return Ok(ModePublication::PublicationUnconfirmed);
        }
        destination.recheck()?;
        verify_stage(
            &mut file,
            &destination.path,
            destination.volume,
            exact,
            original,
        )?;
        Ok(ModePublication::Published)
    })()
    .unwrap_or(if renamed {
        ModePublication::PublicationUnconfirmed
    } else {
        ModePublication::Failed
    });
    if !renamed && !mark_owned_stage_delete(file.as_raw_handle()) {
        return ModePublication::CleanupUnconfirmed;
    }
    result // closing our exclusive stage handle completes any marked deletion
}

fn theme_name(t: u8) -> &'static str {
    match t {
        0 => "тёмная",
        1 => "светлая",
        _ => "по Windows",
    }
}
fn motion_name(reduced: bool) -> &'static str {
    if reduced {
        "меньше движения"
    } else {
        "обычное движение"
    }
}

impl App {
    pub(super) unsafe fn export_nexora_mode(&mut self) {
        if self.native.page != panels::Page::Settings
            || self.native.section != 2
            || self.guest
            || self.writer.is_none()
        {
            self.note = "Экспорт доступен в разделе оформления локального профиля".into();
            return;
        }
        let before = self.prefs.appearance;
        let Some(payload) = export_mode_profile(before) else {
            self.note = "Не удалось подготовить профиль NEXORA".into();
            return;
        };
        let filter = wide("Профиль NEXORA (*.json)\0*.json\0");
        let title = wide("Сохранить новый профиль для NEXORA");
        let ext = wide("json");
        let mut path = vec![0u16; 32768];
        let name = wide("nexora-browser-appearance.json");
        path[..name.len()].copy_from_slice(&name);
        let mut pick = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.h,
            lpstrFilter: filter.as_ptr(),
            lpstrFile: path.as_mut_ptr(),
            nMaxFile: path.len() as u32,
            lpstrTitle: title.as_ptr(),
            lpstrDefExt: ext.as_ptr(),
            Flags: OFN_EXPLORER
                | OFN_NOCHANGEDIR
                | OFN_PATHMUSTEXIST
                | OFN_NODEREFERENCELINKS
                | OFN_DONTADDTORECENT
                | OFN_NOTESTFILECREATE,
            ..Default::default()
        };
        if GetSaveFileNameW(&mut pick) == 0 {
            self.note = "Экспорт в NEXORA отменён. Файл не создан".into();
            return;
        }
        let Some(end) = path.iter().position(|v| *v == 0) else {
            self.note = "Путь экспорта не принят".into();
            return;
        };
        let chosen = PathBuf::from(OsString::from_wide(&path[..end]));
        let Ok(destination) = pin_local_mode(&chosen, true) else {
            self.note = "Выбери обычный локальный каталог NTFS и новое имя JSON".into();
            return;
        };
        let (Some(dark), Some(light)) = (
            palette_hex(before.accent, false),
            palette_hex(before.accent, true),
        ) else {
            self.note = "Палитра недоступна".into();
            return;
        };
        let prompt = format!(
            "Имя профиля: {EXPORTED_MODE_NAME}\nТема: {}\nДвижение: {}\nАкцент профиля: {dark} (основной цвет выбранной палитры)\nЦвет светлой палитры браузера: {light}\n\nФайл содержит только оформление, без вкладок, истории, ссылок или имени текущего профиля. Высокая контрастность и оттенки в NEXORA могут отличаться. Существующий файл не заменяется.\nСоздать новый профиль?",
            theme_name(before.theme), motion_name(before.reduced_motion)
        );
        let confirmed = MessageBoxW(
            self.h,
            wide(&prompt).as_ptr(),
            wide("Экспорт оформления в NEXORA").as_ptr(),
            MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONQUESTION,
        ) == IDOK;
        let valid = || {
            self.native.page == panels::Page::Settings
                && self.native.section == 2
                && !self.guest
                && self.writer.is_some()
                && self.prefs.appearance == before
                && !QUEUE.with_borrow(|q| {
                    q.iter().any(|e| {
                        matches!(
                            e,
                            Event::Quit
                                | Event::Command(_)
                                | Event::Accelerator(_, _)
                                | Event::SaveError
                        )
                    })
                })
        };
        if !confirmed || !valid() {
            self.note = "Экспорт в NEXORA отменён. Файл не создан".into();
            return;
        }
        let result = publish_mode_new(&destination, &payload, valid);
        self.note = match result {
            ModePublication::Published => "Новый профиль оформления для NEXORA сохранён",
            ModePublication::Collision => "Файл уже существует. Выбери новое имя; существующий файл не изменён",
            ModePublication::Failed => "Экспорт в NEXORA не выполнен. Новый профиль не создан",
            ModePublication::CleanupUnconfirmed => "Экспорт не подтверждён: возможно, остался временный файл .nexora-mode-*.tmp в выбранной папке",
            ModePublication::PublicationUnconfirmed => "Публикация профиля не подтверждена. Проверь выбранный файл вручную",
        }.into();
    }
    pub(super) unsafe fn import_nexora_mode(&mut self) {
        if self.native.page != panels::Page::Settings
            || self.native.section != 2
            || self.writer.is_none()
        {
            self.note =
                "Импорт доступен только в разделе оформления с доступной записью профиля".into();
            return;
        }
        let filter = wide("Профиль NEXORA (*.json)\0*.json\0");
        let title = wide("Выбрать локальный профиль оформления NEXORA");
        let mut path = vec![0u16; 32768];
        let mut pick = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.h,
            lpstrFilter: filter.as_ptr(),
            lpstrFile: path.as_mut_ptr(),
            nMaxFile: path.len() as u32,
            lpstrTitle: title.as_ptr(),
            Flags: OFN_EXPLORER
                | OFN_NOCHANGEDIR
                | OFN_PATHMUSTEXIST
                | OFN_FILEMUSTEXIST
                | OFN_NODEREFERENCELINKS
                | OFN_DONTADDTORECENT,
            ..Default::default()
        };
        if GetOpenFileNameW(&mut pick) == 0 {
            self.note = "Импорт отменён. Оформление не изменено".into();
            return;
        }
        let Some(end) = path.iter().position(|v| *v == 0) else {
            self.note = "Файл оформления не принят".into();
            return;
        };
        let selected = PathBuf::from(OsString::from_wide(&path[..end]));
        let Ok(pinned) = read_local_mode(&selected) else {
            // No untrusted file path, profile name, bytes or parser error.
            self.note = "Файл не принят: нужен локальный профиль NEXORA v1 до 4 КБ".into();
            return;
        };
        let before = self.prefs.appearance;
        let next = pinned.offer.appearance(before);
        let source = pinned.offer.source_accent();
        let (Some(dark), Some(light)) = (
            palette_hex(next.accent, false),
            palette_hex(next.accent, true),
        ) else {
            self.note = "Палитра недоступна".into();
            return;
        };
        let prompt = format!(
            "Тема: {} → {}\nДвижение: {} → {}\nАкцент: {} → {} из 6 (ближайшая палитра, не точное совпадение)\nЦвет NEXORA: {source}\nЦвет браузера: {dark} (тёмный), {light} (светлый)\n\nВысокая контрастность Windows имеет приоритет. Изменится только внешний вид этого профиля браузера.\nПрименить и сохранить?",
            theme_name(before.theme), theme_name(next.theme),
            motion_name(before.reduced_motion), motion_name(next.reduced_motion),
            before.accent + 1, next.accent + 1
        );
        let confirmed = MessageBoxW(
            self.h,
            wide(&prompt).as_ptr(),
            wide("Импорт оформления NEXORA").as_ptr(),
            MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONQUESTION,
        ) == IDOK;
        if !confirmed
            || self.writer.is_none()
            || self.native.page != panels::Page::Settings
            || self.native.section != 2
            || self.prefs.appearance != before
            || pinned.recheck().is_err()
            || QUEUE.with_borrow(|q| {
                q.iter().any(|e| {
                    matches!(
                        e,
                        Event::Quit
                            | Event::Command(_)
                            | Event::Accelerator(_, _)
                            | Event::SaveError
                    )
                })
            })
        {
            self.note = "Импорт отменён. Оформление не изменено".into();
            return;
        }
        if next == before {
            self.note = "Оформление уже совпадает. Запись не требуется".into();
            return;
        }
        // Only these typed fields (theme/accent/reduced motion) can differ.
        // Legacy light follows the selected native theme as existing render
        // does; all other prefs and actual tabs stay unchanged.
        self.prefs.appearance = next;
        self.prefs.light = match next.theme {
            0 => false,
            1 => true,
            _ => ui::system_light(),
        };
        ui::set_light(self.prefs.light);
        let dark = i32::from(!self.prefs.light);
        DwmSetWindowAttribute(self.h, 20, (&dark as *const i32).cast(), 4);
        self.native.handoff_pending = Some(next);
        KillTimer(self.h, 1);
        self.save();
        self.note = "Оформление изменено в этом окне; сохранение ожидает подтверждения".into();
        drop(pinned);
    }
    pub(super) fn poll_mode_save(&mut self) -> bool {
        let Some(expected) = self.native.handoff_pending else {
            return false;
        };
        if self.prefs.appearance != expected {
            self.native.handoff_pending = None;
            return false;
        }
        match self.writer.as_ref().map(Writer::status) {
            Some(WriteStatus::Pending | WriteStatus::Idle) => false,
            status => {
                self.native.handoff_pending = None;
                self.note = if status == Some(WriteStatus::Stored) {
                    "Профиль оформления NEXORA сохранён в этом браузере"
                } else {
                    "Оформление изменено в окне; запись на диск не подтверждена"
                }
                .into();
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::Appearance;
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };
    const FIXTURE: &[u8] =
        include_bytes!("../../../crates/browser-core/tests/fixtures/nexora-mode-export-v47.json");
    #[test]
    fn lexical_paths_reject_remote_device_stream_alias_and_traversal_before_open() {
        for p in [
            r"\\server\share\mode.json",
            r"\\?\C:\mode.json",
            r"C:\mode.json:secret",
            r"C:\one\..\mode.json",
            r"C:\one\.\mode.json",
            r"C:\NUL.json",
            r"C:\COM¹.json",
            r"C:\one.\mode.json",
            r"C:\one\mode.json.",
            r"C:mode.json",
            r"C:/one/mode.json",
            r"C:\one\\mode.json",
        ] {
            assert!(path_parts(Path::new(p)).is_err());
        }
        assert!(path_parts(Path::new(r"C:\Ordinary Folder\mode.json")).is_ok());
    }
    #[test]
    fn guarded_fixed_ntfs_mode_pin_rejects_hardlinks_and_named_streams() {
        let base = fs::canonicalize(std::env::temp_dir()).unwrap();
        let base = base
            .to_str()
            .unwrap()
            .strip_prefix(r"\\?\")
            .unwrap_or(base.to_str().unwrap());
        let root = Path::new(base).join(format!(
            "Nexora-mode-pin-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _owned = Cleanup(root.clone());
        let source = root.join("mode.json");
        let alias = root.join("alias.json");
        fs::write(&source, FIXTURE).unwrap();
        {
            let pinned =
                read_local_mode(&source).expect("exact fixed NTFS fixture could not be pinned");
            assert!(pinned.recheck().is_ok());
            // Open without writing/truncating: exact retained file sharing denies it.
            assert!(File::options().write(true).open(&source).is_err());
            assert!(fs::rename(&source, &alias).is_err());
            assert_eq!(pinned.offer.appearance(Appearance::default()).theme, 1);
        }
        fs::hard_link(&source, &alias).unwrap();
        assert!(read_local_mode(&source).is_err() && read_local_mode(&alias).is_err());
        fs::remove_file(&alias).unwrap();
        // Alternate data stream on this owned source only.
        let stream = PathBuf::from(format!("{}:extra", source.display()));
        fs::write(&stream, b"synthetic").unwrap();
        assert!(read_local_mode(&source).is_err());
        fs::remove_file(stream).unwrap();
        assert_eq!(fs::read(&source).unwrap(), FIXTURE);
        assert!(read_local_mode(&source).is_ok());
        // Real symlink prevention where the disposable Windows user can
        // create it. No privilege, policy or Developer Mode changes.
        match std::os::windows::fs::symlink_file(&source, &alias) {
            Ok(()) => {
                assert!(read_local_mode(&alias).is_err());
                fs::remove_file(&alias).unwrap();
            }
            Err(e) if matches!(e.raw_os_error(), Some(1314 | 5 | 50)) => {
                eprintln!("SKIP source reparse fixture: OS denies link creation")
            }
            Err(e) => panic!("unexpected owned link fixture result: {:?}", e.kind()),
        }
        let sub = root.join("sub");
        let linked = root.join("redirect");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("mode.json"), FIXTURE).unwrap();
        match std::os::windows::fs::symlink_dir(&sub, &linked) {
            Ok(()) => {
                assert!(read_local_mode(&linked.join("mode.json")).is_err());
                fs::remove_dir(&linked).unwrap();
            }
            Err(e) if matches!(e.raw_os_error(), Some(1314 | 5 | 50)) => {
                eprintln!("SKIP intermediate reparse fixture: OS denies link creation")
            }
            Err(e) => panic!("unexpected owned directory link fixture: {:?}", e.kind()),
        }
        assert_eq!(fs::read(&source).unwrap(), FIXTURE);
    }
    #[test]
    fn guarded_fixed_ntfs_publication_creates_exact_new_leaf_or_cleans_only_own_stage() {
        use std::cell::Cell;
        let base = fs::canonicalize(std::env::temp_dir()).unwrap();
        let base = base
            .to_str()
            .unwrap()
            .strip_prefix(r"\\?\")
            .unwrap_or(base.to_str().unwrap());
        let root = Path::new(base).join(format!(
            "Nexora-mode-export-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _owned = Cleanup(root.clone());
        const EXACT: &[u8] = include_bytes!(
            "../../../crates/browser-core/tests/fixtures/nexora-browser-mode-export-v51.json"
        );
        let appearance = Appearance {
            theme: 1,
            accent: 0,
            reduced_motion: true,
            ..Appearance::default()
        };
        assert_eq!(export_mode_profile(appearance).unwrap(), EXACT);
        let publish = |target: &Path| {
            publish_mode_new(
                &pin_local_mode(target, true).expect("fixed NTFS output parent"),
                EXACT,
                || true,
            )
        };
        let no_stage = || {
            assert!(fs::read_dir(&root).unwrap().all(|e| !e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".nexora-mode-")))
        };
        let output = root.join("created.json");
        assert_eq!(publish(&output), ModePublication::Published);
        assert_eq!(fs::read(&output).unwrap(), EXACT);
        assert_eq!(
            read_local_mode(&output)
                .unwrap()
                .offer
                .appearance(appearance),
            appearance
        );
        no_stage();
        // Existing ordinary file never overwritten (exact collision status).
        let existing = root.join("existing.json");
        fs::write(&existing, b"owned older bytes").unwrap();
        assert_eq!(publish(&existing), ModePublication::Collision);
        assert_eq!(fs::read(&existing).unwrap(), b"owned older bytes");
        no_stage();
        // Cancellation after actual stage write/readback and before rename:
        // delete only that same handle and leave all prior files unchanged.
        let cancelled = root.join("cancelled.json");
        let calls = Cell::new(0);
        assert_eq!(
            publish_mode_new(&pin_local_mode(&cancelled, true).unwrap(), EXACT, || {
                calls.set(calls.get() + 1);
                calls.get() == 1
            }),
            ModePublication::Failed
        );
        assert_eq!(calls.get(), 2);
        assert!(!cancelled.exists());
        no_stage();
        // A competing ordinary file created after verified stage is still a
        // collision, not a bypass of an initial exists() test.
        let racing = root.join("racing.json");
        let calls = Cell::new(0);
        assert_eq!(
            publish_mode_new(&pin_local_mode(&racing, true).unwrap(), EXACT, || {
                calls.set(calls.get() + 1);
                if calls.get() == 2 {
                    fs::write(&racing, b"competing bytes").unwrap();
                }
                true
            }),
            ModePublication::Collision
        );
        assert_eq!(fs::read(&racing).unwrap(), b"competing bytes");
        no_stage();
        let alias = root.join("linked.json");
        fs::hard_link(&existing, &alias).unwrap();
        assert_ne!(publish(&alias), ModePublication::Published);
        assert_eq!(fs::read(&alias).unwrap(), b"owned older bytes");
        assert_eq!(fs::read(&existing).unwrap(), b"owned older bytes");
        fs::remove_file(&alias).unwrap();
        let ads = PathBuf::from(format!("{}:extra", existing.display()));
        fs::write(&ads, b"stream bytes").unwrap();
        assert!(pin_local_mode(&ads, true).is_err());
        assert_ne!(publish(&existing), ModePublication::Published);
        assert_eq!(fs::read(&existing).unwrap(), b"owned older bytes");
        assert_eq!(fs::read(&ads).unwrap(), b"stream bytes");
        fs::remove_file(&ads).unwrap();
        no_stage();
        match std::os::windows::fs::symlink_file(&existing, &alias) {
            Ok(()) => {
                assert_ne!(publish(&alias), ModePublication::Published);
                assert!(fs::symlink_metadata(&alias)
                    .unwrap()
                    .file_type()
                    .is_symlink());
                assert_eq!(fs::read(&existing).unwrap(), b"owned older bytes");
                fs::remove_file(&alias).unwrap();
            }
            Err(e) if matches!(e.raw_os_error(), Some(1314 | 5 | 50)) => {
                eprintln!("SKIP existing reparse output fixture: OS denies link creation")
            }
            Err(e) => panic!("unexpected owned link fixture result: {:?}", e.kind()),
        }
        let safe = root.join("safe");
        let linked = root.join("redirect");
        fs::create_dir(&safe).unwrap();
        match std::os::windows::fs::symlink_dir(&safe, &linked) {
            Ok(()) => {
                assert!(pin_local_mode(&linked.join("rejected.json"), true).is_err());
                assert_eq!(fs::read_dir(&safe).unwrap().count(), 0);
                fs::remove_dir(&linked).unwrap();
            }
            Err(e) if matches!(e.raw_os_error(), Some(1314 | 5 | 50)) => {
                eprintln!("SKIP reparse output parent fixture: OS denies link creation")
            }
            Err(e) => panic!(
                "unexpected owned directory link fixture result: {:?}",
                e.kind()
            ),
        }
        no_stage();
        assert_eq!(fs::read(&output).unwrap(), EXACT);
    }
}
