use std::{collections::HashSet, mem::size_of};
use windows_sys::Win32::{
    Foundation::*,
    System::{Diagnostics::ToolHelp::*, ProcessStatus::*, SystemInformation::*, Threading::*},
};

pub unsafe fn available() -> Option<u64> {
    let mut info = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    (GlobalMemoryStatusEx(&mut info) != 0).then_some(info.ullAvailPhys >> 20)
}
pub unsafe fn snapshot() -> String {
    let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if snap == INVALID_HANDLE_VALUE {
        return "Данные недоступны".into();
    }
    let mut p = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut tree = vec![];
    let mut ok = Process32FirstW(snap, &mut p);
    while ok != 0 {
        tree.push((p.th32ParentProcessID, p.th32ProcessID));
        ok = Process32NextW(snap, &mut p)
    }
    CloseHandle(snap);
    let mut ids = HashSet::from([GetCurrentProcessId()]);
    loop {
        let count = ids.len();
        for &(parent, child) in &tree {
            if ids.contains(&parent) {
                ids.insert(child);
            }
        }
        if count == ids.len() {
            break;
        }
    }
    let mut total = 0;
    let mut read = 0;
    for &id in &ids {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, id);
        if handle.is_null() {
            continue;
        }
        let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
        if K32GetProcessMemoryInfo(
            handle,
            (&mut m as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
            size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ) != 0
        {
            total += m.PrivateUsage;
            read += 1;
        }
        CloseHandle(handle);
    }
    format!("Private commit     {} МиБ\nПроцессы     {read} из {}\n\nСнимок дерева оболочки и дочерних процессов.\nОбщая память не суммируется. Процессы вне дерева\nне включены. Расход отдельных вкладок недоступен.",total>>20,ids.len())
}
