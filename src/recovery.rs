use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::backdrop;
use crate::win32::{
    current_exe_path, query_process_image_path, trim_process_memory, utf16, CloseHandle,
    CreateEventW, GetCurrentProcessId, OpenEventW, OpenProcess, SetEvent, WaitForSingleObject,
    HANDLE,
};

pub const ARGUMENT: &str = "--restore-backdrop";
const READY_PREFIX: &str = r"Local\TaskbarStudio.BackdropRecovery.";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct BackdropRecovery {
    pub owner_id: i32,
    ready: HANDLE,
    watcher: Option<Child>,
    token_counter: u64,
}

impl BackdropRecovery {
    pub fn new() -> Self {
        Self {
            owner_id: unsafe { GetCurrentProcessId() } as i32,
            ready: null_mut(),
            watcher: None,
            token_counter: 0,
        }
    }

    pub fn is_ready(&mut self) -> bool {
        if let Some(ref mut child) = self.watcher {
            if matches!(child.try_wait(), Ok(None)) {
                return !self.ready.is_null() && unsafe { WaitForSingleObject(self.ready, 0) } == 0;
            }
        }
        self.dispose();
        self.token_counter = self.token_counter.wrapping_add(1);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let token = format!("{:016x}{:016x}", nanos as u64, (self.owner_id as u64) ^ (self.token_counter << 32));
        let event_name = utf16(&format!("{}{}", READY_PREFIX, token));
        let ev = unsafe { CreateEventW(null(), 1, 0, event_name.as_ptr()) };
        if ev.is_null() {
            return false;
        }
        let exe = current_exe_path();
        match Command::new(exe)
            .args([ARGUMENT, &self.owner_id.to_string(), &token])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            Ok(child) => {
                self.ready = ev;
                self.watcher = Some(child);
            }
            Err(_) => {
                unsafe { CloseHandle(ev); }
            }
        }
        false
    }

    pub fn run(args: &[String]) -> i32 {
        if args.len() != 3 { return 1; }
        let Ok(pid) = args[1].parse::<u32>() else { return 1; };
        if pid == 0 { return 1; }
        let token = &args[2];
        if token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) { return 1; }

        let owner = unsafe { OpenProcess(0x0010_0000 | 0x1000, 0, pid) }; // SYNCHRONIZE | QUERY_LIMITED
        if owner.is_null() { return 1; }

        let self_path = current_exe_path();
        let owner_path = query_process_image_path(pid).unwrap_or_default();
        if !owner_path.eq_ignore_ascii_case(&self_path) {
            unsafe { CloseHandle(owner); }
            return 1;
        }

        let ev_name = utf16(&format!("{}{}", READY_PREFIX, token));
        let signal = unsafe { OpenEventW(0x0002, 0, ev_name.as_ptr()) }; // EVENT_MODIFY_STATE
        if signal.is_null() {
            unsafe { CloseHandle(owner); }
            return 1;
        }
        unsafe {
            SetEvent(signal);
            CloseHandle(signal);
        }

        // Drop idle working set to <1 MB before blocking on the tray process lifetime.
        trim_process_memory();
        unsafe {
            WaitForSingleObject(owner, 0xFFFF_FFFF);
            CloseHandle(owner);
        }

        for _ in 0..3 {
            if backdrop::restore_external_changes(pid as i32) {
                return 0;
            }
            thread::sleep(Duration::from_millis(100));
        }
        1
    }

    pub fn dispose(&mut self) {
        self.watcher = None;
        if !self.ready.is_null() {
            unsafe { CloseHandle(self.ready); }
            self.ready = null_mut();
        }
    }
}

impl Drop for BackdropRecovery {
    fn drop(&mut self) {
        self.dispose();
    }
}
