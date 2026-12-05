//! A machine's turn, on the host: which session calls vma, whether a
//! process still runs, the lock every vma on the host takes to change a
//! turn, and the book read from and written to the machine's extra data.
//! What a turn allows and what is said of it are the core's.

use super::vbox::Machine;
use crate::core::turn::{self, Book, Process};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_INVALID_PARAMETER, FILETIME, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcessId, GetExitCodeProcess, GetProcessTimes, OpenProcess,
    PROCESS_QUERY_LIMITED_INFORMATION, ReleaseMutex, WaitForSingleObject,
};
use windows::core::{HRESULT, w};

/// `STILL_ACTIVE`: the exit code of a process that hasn't ended.
const STILL_ACTIVE: u32 = 259;
/// How long a vma waits for another to finish changing a turn, in ms.
const LOCK_WAIT: u32 = 15_000;

/// Who calls: the key of the session vma runs under, and of this process.
#[derive(Clone)]
pub struct Me {
    pub caller: String,
    pub own: String,
}

impl Me {
    /// Finds the session above this process, as the core picks it from
    /// the processes running.
    pub fn find() -> Result<Me, String> {
        let processes = processes()?;
        let own = unsafe { GetCurrentProcessId() };
        let session = turn::session(&processes, own, started);
        let key = |id| {
            started(id)
                .map(|at| turn::key(id, at))
                .ok_or_else(|| "vma can't read when the session that runs it started".to_string())
        };
        Ok(Me {
            caller: key(session)?,
            own: key(own)?,
        })
    }

    /// Whether the process a key names still runs: this one's always,
    /// another's where it can't be told.
    pub fn alive(&self, key: &str) -> bool {
        key == self.caller || key == self.own || alive(key)
    }
}

/// The time, in milliseconds since 1970, as the book counts it.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The processes running, each with its parent and its program.
fn processes() -> Result<Vec<Process>, String> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
        .map_err(|e| format!("the processes running can't be listed: {e}"))?;
    let mut list = Vec::new();
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok();
    while more {
        let len = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        list.push(Process {
            id: entry.th32ProcessID,
            parent: entry.th32ParentProcessID,
            program: String::from_utf16_lossy(&entry.szExeFile[..len]),
        });
        more = unsafe { Process32NextW(snapshot, &mut entry) }.is_ok();
    }
    unsafe {
        let _ = CloseHandle(snapshot);
    }
    Ok(list)
}

/// When a process started, in 100 ns steps since 1601; `None` where it is
/// gone or can't be read.
fn started(id: u32) -> Option<u64> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let at = created(handle);
        let _ = CloseHandle(handle);
        at
    }
}

fn created(handle: HANDLE) -> Option<u64> {
    let (mut created, mut exited, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    unsafe { GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) }.ok()?;
    Some(u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime))
}

/// Whether the process a key names still runs. One that can't be opened
/// for another reason than being gone, as another user's, is taken as
/// running: a turn is never ended on a guess.
fn alive(key: &str) -> bool {
    let Some((id, at)) = turn::process_of(key) else {
        return false;
    };
    unsafe {
        let handle = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) {
            Ok(handle) => handle,
            Err(e) => return e.code() != HRESULT::from_win32(ERROR_INVALID_PARAMETER.0),
        };
        let mut code = 0u32;
        let running = created(handle) == Some(at)
            && GetExitCodeProcess(handle, &mut code).is_ok()
            && code == STILL_ACTIVE;
        let _ = CloseHandle(handle);
        running
    }
}

/// The lock every vma on the host takes to change a turn, held until
/// dropped: VirtualBox's extra data has no compare and swap.
pub struct Lock(HANDLE);

impl Lock {
    pub fn take() -> Result<Lock, String> {
        let mutex = unsafe { CreateMutexW(None, false, w!("Local\\vma-turns")) }
            .map_err(|e| format!("the turns' lock can't be made: {e}"))?;
        let got = unsafe { WaitForSingleObject(mutex, LOCK_WAIT) };
        // One a vma held as it ended is the next one's all the same.
        if got == WAIT_OBJECT_0 || got == WAIT_ABANDONED {
            return Ok(Lock(mutex));
        }
        unsafe {
            let _ = CloseHandle(mutex);
        }
        Err("another vma has held the turns' lock for 15 s: try again".into())
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

/// A machine's book as its extra data holds it, and those values, to tell
/// what changed.
pub fn read(machine: &Machine) -> Result<(Book, Vec<String>), String> {
    let values = machine.extra(&turn::KEYS)?;
    let book = Book::read([&values[0], &values[1], &values[2]]);
    Ok((book, values))
}

/// Writes the keys of `book` that differ from `before`.
pub fn write(machine: &Machine, book: &Book, before: &[String]) -> Result<(), String> {
    let values = book.values();
    let changed: Vec<(&str, &str)> = turn::KEYS
        .iter()
        .zip(&values)
        .zip(before)
        .filter(|((_, now), was)| now != was)
        .map(|((key, now), _)| (*key, now.as_str()))
        .collect();
    if changed.is_empty() {
        return Ok(());
    }
    machine.set_extra(&changed)
}
