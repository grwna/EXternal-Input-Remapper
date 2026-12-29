use crate::input::Action;
use std::sync::{mpsc, Mutex};
use std::thread;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellJob {
    pub command: String,
    pub args: Option<String>,
    pub working_dir: Option<String>,
    pub hide_window: bool,
}

impl ShellJob {
    pub fn from_action(action: &Action) -> Option<Self> {
        match action {
            Action::ShellCommand {
                command,
                args,
                working_dir,
                hide_window,
            } => Some(Self {
                command: command.clone(),
                args: args.clone(),
                working_dir: working_dir.clone(),
                hide_window: *hide_window,
            }),
            _ => None,
        }
    }
}

pub struct WorkerHandle {
    tx: Mutex<Option<mpsc::Sender<ShellJob>>>,
    join: Option<thread::JoinHandle<()>>,
}

impl WorkerHandle {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel::<ShellJob>();
        let join = thread::spawn(move || {
            #[cfg(windows)]
            let _com = ComGuard::init_sta();
            while let Ok(job) = rx.recv() {
                execute_job(&job);
            }
        });
        Self {
            tx: Mutex::new(Some(tx)),
            join: Some(join),
        }
    }

    pub fn submit(&self, job: ShellJob) {
        if let Ok(guard) = self.tx.lock() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(job);
            }
        }
    }

    pub fn shutdown(mut self) {
        if let Ok(mut guard) = self.tx.lock() {
            let _ = guard.take();
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for WorkerHandle {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.tx.lock() {
            let _ = guard.take();
        }
    }
}

#[cfg(windows)]
fn should_use_shell_execute(command: &str) -> bool {
    let trimmed = command.trim().trim_matches('"');
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("://") || lower.starts_with("ms-settings:") {
        return true;
    }
    let Some((_, ext)) = lower.rsplit_once('.') else {
        return false;
    };
    matches!(
        ext,
        "bat"
            | "cmd"
            | "lnk"
            | "ps1"
            | "vbs"
            | "url"
            | "txt"
            | "pdf"
            | "doc"
            | "docx"
            | "xlsx"
            | "html"
            | "htm"
    )
}

#[cfg(windows)]
fn build_command_line(command: &str, args: Option<&str>) -> String {
    let trimmed = command.trim();
    let base = if trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed.to_string()
    } else if trimmed.contains(' ') {
        format!("\"{trimmed}\"")
    } else {
        trimmed.to_string()
    };
    match args.map(str::trim).filter(|a| !a.is_empty()) {
        Some(a) => format!("{base} {a}"),
        None => base,
    }
}

#[cfg(windows)]
fn win32_error_code(err: &windows::core::Error) -> u32 {
    let code = err.code().0 as u32;
    if code & 0xFFFF_0000 == 0x8007_0000 {
        code & 0xFFFF
    } else {
        code
    }
}

#[cfg(windows)]
struct ComGuard {
    should_uninit: bool,
}

#[cfg(windows)]
impl ComGuard {
    fn init_sta() -> Self {
        use windows::Win32::System::Com::{
            CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
        };
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

#[cfg(windows)]
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

#[cfg(windows)]
fn is_shell_fallback_error(code: u32) -> bool {
    use windows::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_BAD_EXE_FORMAT, ERROR_ELEVATION_REQUIRED, ERROR_FILE_NOT_FOUND,
    };
    code == ERROR_BAD_EXE_FORMAT.0
        || code == ERROR_ELEVATION_REQUIRED.0
        || code == ERROR_ACCESS_DENIED.0
        || code == ERROR_FILE_NOT_FOUND.0
}

#[cfg(windows)]
fn run_shell_execute(job: &ShellJob) {
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};

    let command = job.command.trim().trim_matches('"');
    let file_w: Vec<u16> = command.encode_utf16().chain(Some(0)).collect();
    let args_w: Option<Vec<u16>> = job
        .args
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|s| s.encode_utf16().chain(Some(0)).collect());
    let dir_w: Option<Vec<u16>> = job
        .working_dir
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|s| s.encode_utf16().chain(Some(0)).collect());
    let show = if job.hide_window {
        SW_HIDE
    } else {
        SW_SHOWNORMAL
    };

    unsafe {
        let res = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(file_w.as_ptr()),
            args_w
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            dir_w
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            show,
        );
        if (res.0 as isize) <= 32 {
            eprintln!(
                "[worker] ShellExecuteW failed for \"{command}\" (code {})",
                res.0 as isize
            );
        }
    }
}

#[cfg(windows)]
fn execute_job(job: &ShellJob) {
    use std::mem::size_of;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        CreateProcessW, CREATE_NO_WINDOW, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION,
        STARTF_USESHOWWINDOW, STARTUPINFOW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};

    if should_use_shell_execute(&job.command) {
        run_shell_execute(job);
        return;
    }

    let cmdline = build_command_line(&job.command, job.args.as_deref());
    let mut cmdline_w: Vec<u16> = cmdline.encode_utf16().chain(Some(0)).collect();
    let dir_w: Option<Vec<u16>> = job
        .working_dir
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|s| s.encode_utf16().chain(Some(0)).collect());
    let flags = if job.hide_window {
        CREATE_NO_WINDOW
    } else {
        PROCESS_CREATION_FLAGS(0)
    };
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESHOWWINDOW,
        wShowWindow: if job.hide_window {
            SW_HIDE.0 as u16
        } else {
            SW_SHOWNORMAL.0 as u16
        },
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();

    let result = unsafe {
        CreateProcessW(
            PCWSTR::null(),
            Some(PWSTR(cmdline_w.as_mut_ptr())),
            None,
            None,
            false,
            flags,
            None,
            dir_w
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            &startup,
            &mut pi,
        )
    };
    match result {
        Ok(()) => unsafe {
            let _ = CloseHandle(pi.hThread);
            let _ = CloseHandle(pi.hProcess);
        },
        Err(e) if is_shell_fallback_error(win32_error_code(&e)) => {
            run_shell_execute(job);
        }
        Err(e) => {
            eprintln!(
                "[worker] CreateProcessW failed for \"{}\": {e}",
                job.command
            );
        }
    }
}

#[cfg(not(windows))]
fn execute_job(_job: &ShellJob) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_submit_and_shutdown() {
        let worker = WorkerHandle::spawn();
        let action = Action::ShellCommand {
            command: "echo".into(),
            args: Some("hello".into()),
            working_dir: None,
            hide_window: true,
        };
        worker.submit(ShellJob::from_action(&action).unwrap());
        assert!(ShellJob::from_action(&Action::NoChange).is_none());
        worker.shutdown();
    }
}
