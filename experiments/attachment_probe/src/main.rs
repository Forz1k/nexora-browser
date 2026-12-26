//! Separate synthetic attachment-security probe. Never integrated into NEXORA V0.5.
//! No downloading, arbitrary destination, executable inspection, or execution.
//! Actual hosted Windows only; a compile is not a successful OS-policy test.
#[cfg(not(windows))]
fn main() {
    println!("NOT_RUN: Windows Attachment Services required");
}

#[cfg(windows)]
fn main() {
    if std::env::args().skip(1).ne(["--hosted-lab"])
        || std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true")
        || std::env::var("RUNNER_ENVIRONMENT").as_deref() != Ok("github-hosted")
    {
        println!("NOT_RUN: disposable GitHub-hosted Windows only");
        std::process::exit(2);
    }
    match lab::run() {
        Ok(()) => println!(r#"{{"status":"PASS_LIMITED_OS_ATTACHMENT_PROBE"}}"#),
        Err(e) => {
            println!(r#"{{"status":"BLOCKED_OR_FAIL","stage":"{}"}}"#, e);
            std::process::exit(2);
        }
    }
}

#[cfg(windows)]
mod lab {
    use std::fs::{self, File, OpenOptions};
    use std::io::{Read, Write};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::os::windows::io::AsRawHandle;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};
    use windows::core::{w, Interface, GUID, PCWSTR};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, MoveFileExW, BY_HANDLE_FILE_INFORMATION,
        FILE_ATTRIBUTE_REPARSE_POINT, MOVEFILE_WRITE_THROUGH,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{AttachmentServices, IAttachmentExecute};

    const DATA: &[u8] = b"NEXORA synthetic plain text document.\r\n";
    const COLLISION_DATA: &[u8] = b"NEXORA synthetic existing destination.\r\n";
    const CLIENT: GUID = GUID::from_u128(0x7d8f1604_d7bd_437d_afd1_b5a88c95fe25);

    // Every fixture component must remain a real file/directory, not a reparse point.
    fn ordinary(path: &Path) -> bool {
        fs::symlink_metadata(path).is_ok_and(|m| {
            m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 && !m.file_type().is_symlink()
        })
    }

    fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str().encode_wide().chain([0]).collect()
    }

    fn info(f: &File) -> Option<(u32, u32, u32, u32, u32)> {
        let mut i = BY_HANDLE_FILE_INFORMATION::default();
        unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut i) }.ok()?;
        Some((
            i.dwVolumeSerialNumber,
            i.nFileIndexHigh,
            i.nFileIndexLow,
            i.nNumberOfLinks,
            i.dwFileAttributes,
        ))
    }

    fn valid_file(p: &Path, expected: &[u8]) -> Option<(u32, u32, u32)> {
        if !ordinary(p) {
            return None;
        }
        let mut f = OpenOptions::new().read(true).share_mode(0).open(p).ok()?;
        let i = info(&f)?;
        if i.3 != 1 || i.4 & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return None;
        }
        let mut data = Vec::new();
        (&mut f)
            .take((expected.len() + 1) as u64)
            .read_to_end(&mut data)
            .ok()?;
        (data == expected).then_some((i.0, i.1, i.2))
    }

    fn create(p: &Path, body: &[u8]) -> Result<(), &'static str> {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(p)
            .map_err(|_| "create_new_fixture")?;
        f.write_all(body).map_err(|_| "write_fixture")?;
        f.sync_all().map_err(|_| "flush_fixture")
    }

    // Read only the fixed Zone.Identifier stream belonging to this exact synthetic file.
    // S_OK without observed mark is not accepted. The mark is provenance, not proof of AV.
    fn zone(path: &Path) -> Option<u32> {
        let mut ads = path.as_os_str().to_os_string();
        ads.push(":Zone.Identifier");
        let mut content = Vec::new();
        File::open(PathBuf::from(ads))
            .ok()?
            .take(4097)
            .read_to_end(&mut content)
            .ok()?;
        if content.len() > 4096 {
            return None;
        }
        let body = String::from_utf8_lossy(&content);
        let mut in_zone = false;
        let mut result = None;
        for l in body.lines().map(str::trim) {
            if l.starts_with('[') {
                in_zone = l.eq_ignore_ascii_case("[ZoneTransfer]");
            }
            if in_zone && l.starts_with("ZoneId=") {
                if result.is_some() {
                    return None;
                }
                result = l["ZoneId=".len()..].parse::<u32>().ok();
            }
        }
        result
    }

    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }

    fn apply_attachment_policy(path: &Path) -> Result<(), &'static str> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .map_err(|_| "com_init")?;
        let _com = Com;
        let ae: IAttachmentExecute =
            unsafe { CoCreateInstance(&AttachmentServices, None, CLSCTX_INPROC_SERVER) }
                .map_err(|_| "attachment_services_unavailable")?;
        unsafe { ae.SetClientGuid(&CLIENT) }.map_err(|_| "set_client_guid")?;
        unsafe { ae.SetClientTitle(w!("NEXORA synthetic attachment probe")) }
            .map_err(|_| "client_title")?;
        let p = wide(path);
        unsafe { ae.SetLocalPath(PCWSTR(p.as_ptr())) }.map_err(|_| "local_path")?;
        // Reserved, synthetic source; no download or sensitive URL. Policy may use its perceived zone.
        unsafe { ae.SetSource(w!("https://example.invalid/nexora-lab/fixture.txt")) }
            .map_err(|_| "set_source")?;
        // Preserve the actual HRESULT: S_FALSE specifically means prompt, not approval.
        let hr = unsafe { (Interface::vtable(&ae).CheckPolicy)(Interface::as_raw(&ae)) };
        println!(
            r#"{{"stage":"check_policy","hresult":"{:08x}"}}"#,
            hr.0 as u32
        );
        use nexora_attachment_lab::{classify_policy_hresult, PolicyObservation};
        match classify_policy_hresult(hr.0) {
            PolicyObservation::Enable => (),
            PolicyObservation::PromptRequired => return Err("policy_requires_user_prompt"),
            PolicyObservation::DeniedOrUnknown => return Err("policy_denied_or_unknown"),
        }
        let hr = unsafe { (Interface::vtable(&ae).Save)(Interface::as_raw(&ae)) };
        println!(
            r#"{{"stage":"attachment_save","hresult":"{:08x}"}}"#,
            hr.0 as u32
        );
        if hr.0 != 0 {
            return Err("attachment_save_denied_or_unknown");
        }
        Ok(())
    }

    fn move_once(from: &Path, to: &Path) -> bool {
        // No REPLACE_EXISTING and no COPY_ALLOWED. Same-volume move preserves origin metadata
        // only if proven by re-opening the test file and comparing its stream and identity.
        let from = wide(from);
        let to = wide(to);
        unsafe {
            MoveFileExW(
                PCWSTR(from.as_ptr()),
                PCWSTR(to.as_ptr()),
                MOVEFILE_WRITE_THROUGH,
            )
        }
        .is_ok()
    }

    pub fn run() -> Result<(), &'static str> {
        let temp = std::env::temp_dir();
        if !temp.is_absolute() || !temp.ancestors().all(ordinary) {
            return Err("temp_path_unverified");
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "clock")?
            .as_nanos();
        let root = temp.join(format!(
            "NexoraAttachmentLab-{}-{}",
            std::process::id(),
            stamp
        ));
        // Exclusive creation — no reuse. Only three fixed file names in this directory.
        fs::create_dir(&root).map_err(|_| "exclusive_directory_create")?;
        let source = root.join("fixture.txt");
        let dest = root.join("released.txt");
        let collision = root.join("existing.txt");
        let result = (|| {
            if !ordinary(&root) {
                return Err("directory_reparse");
            }
            create(&source, DATA)?;
            create(&collision, COLLISION_DATA)?;
            let id = valid_file(&source, DATA).ok_or("source_identity")?;
            apply_attachment_policy(&source)?;
            if valid_file(&source, DATA) != Some(id) {
                return Err("attachment_modified_or_removed");
            }
            let z = zone(&source).ok_or("origin_mark_unavailable")?;
            println!(r#"{{"stage":"mark_observed","zone":{}}}"#, z);
            if !matches!(z, 3 | 4) {
                return Err("unexpected_origin_zone");
            }
            if move_once(&source, &collision) || valid_file(&collision, COLLISION_DATA).is_none() {
                return Err("collision_not_preserved");
            }
            if valid_file(&source, DATA) != Some(id) || zone(&source) != Some(z) {
                return Err("source_damaged_after_collision");
            }
            if !move_once(&source, &dest) {
                return Err("same_volume_move_failed");
            }
            if source.exists() || valid_file(&dest, DATA) != Some(id) || zone(&dest) != Some(z) {
                return Err("identity_or_mark_not_preserved");
            }
            println!(
                r#"{{"stage":"same_volume_nonreplace_move","identity_stable":true,"mark_preserved":true,"collision_preserved":true}}"#
            );
            Ok(())
        })();
        // Cleanup only named synthetic fixtures; no recursive operation or personal files.
        let mut clean = true;
        for p in [&source, &dest, &collision] {
            match fs::symlink_metadata(p) {
                Ok(_) if ordinary(p) && ordinary(&root) => {
                    if fs::remove_file(p).is_err() {
                        clean = false;
                    }
                }
                Ok(_) => clean = false,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(_) => clean = false,
            }
        }
        if !ordinary(&root) || fs::remove_dir(&root).is_err() {
            clean = false;
        }
        if !clean {
            return Err("fixture_cleanup_incomplete");
        }
        result
    }
}
