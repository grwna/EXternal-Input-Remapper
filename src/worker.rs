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
                ..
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
            let _com = crate::win32::ComGuard::init_sta();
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

#[cfg(any(windows, test))]
fn split_command_target(command: &str) -> (&str, Option<&str>) {
    let trimmed = command.trim();
    if let Some(after_open) = trimmed.strip_prefix('"') {
        if let Some(close_idx) = after_open.find('"') {
            let target = &after_open[..close_idx];
            let rest = after_open[close_idx + 1..].trim();
            let inline_args = if rest.is_empty() { None } else { Some(rest) };
            return (target, inline_args);
        }
        return (after_open, None);
    }
    (trimmed, None)
}

#[cfg(any(windows, test))]
fn is_ps1_script(command: &str) -> bool {
    let (target, _) = split_command_target(command);
    let lower = target.to_ascii_lowercase();
    lower.rsplit_once('.').is_some_and(|(_, ext)| ext == "ps1")
}

#[cfg(any(windows, test))]
fn should_use_shell_execute(command: &str) -> bool {
    let (target, _) = split_command_target(command);
    let lower = target.to_ascii_lowercase();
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

#[cfg(any(windows, test))]
fn build_command_line(command: &str, args: Option<&str>) -> String {
    let trimmed = command.trim();
    let (target, inline_args) = split_command_target(trimmed);
    let mut cmdline = if is_ps1_script(trimmed) {
        let mut s = format!("powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"{target}\"");
        if let Some(inline) = inline_args {
            s.push(' ');
            s.push_str(inline);
        }
        s
    } else if trimmed.starts_with('"') {
        trimmed.to_string()
    } else if trimmed.contains(' ') {
        format!("\"{trimmed}\"")
    } else {
        trimmed.to_string()
    };
    if let Some(a) = args.map(str::trim).filter(|a| !a.is_empty()) {
        cmdline.push(' ');
        cmdline.push_str(a);
    }
    cmdline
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
        Err(e)
            if !is_ps1_script(&job.command)
                && is_shell_fallback_error(crate::win32::win32_error_code(&e)) =>
        {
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
            label: None,
        };
        worker.submit(ShellJob::from_action(&action).unwrap());
        assert!(ShellJob::from_action(&Action::NoChange).is_none());
        worker.shutdown();
    }

    #[test]
    fn shell_execute_routing() {
        assert!(!should_use_shell_execute(r"C:\Apps\tool.exe"));
        assert!(!should_use_shell_execute(
            r#""C:\Program Files\App\tool.exe" --flag"#
        ));
        assert!(!should_use_shell_execute(
            r#""C:\Program Files\App\viewer.exe" "C:\docs\file.txt""#
        ));
        assert!(!is_ps1_script(
            r#""C:\Program Files\App\viewer.exe" "C:\docs\file.txt""#
        ));
        assert!(!is_ps1_script(
            r#""C:\Program Files\PowerShell\7\pwsh.exe" -File "C:\scripts\job.ps1""#
        ));
        assert!(!should_use_shell_execute(r"C:\scripts\run.ps1"));
        assert!(should_use_shell_execute(r"C:\scripts\run.bat"));
        assert!(should_use_shell_execute(r"C:\scripts\run.cmd"));
        assert!(should_use_shell_execute("https://example.com"));
        assert!(should_use_shell_execute("ms-settings:display"));
    }

    #[test]
    fn build_command_line_handles_spaces_quotes_and_ps1() {
        assert_eq!(
            build_command_line("notepad.exe", Some("notes.txt")),
            "notepad.exe notes.txt"
        );
        assert_eq!(
            build_command_line(r"C:\Program Files\App\tool.exe", Some("--flag")),
            r#""C:\Program Files\App\tool.exe" --flag"#
        );
        assert_eq!(
            build_command_line(r#""C:\Program Files\App\tool.exe" --flag"#, None),
            r#""C:\Program Files\App\tool.exe" --flag"#
        );
        assert_eq!(
            build_command_line(r#""C:\Program Files\App\tool.exe" --flag"#, Some("--extra")),
            r#""C:\Program Files\App\tool.exe" --flag --extra"#
        );
        assert_eq!(
            build_command_line(
                r#""C:\Program Files\App\viewer.exe" "C:\docs\file.txt""#,
                None
            ),
            r#""C:\Program Files\App\viewer.exe" "C:\docs\file.txt""#
        );
        assert_eq!(
            build_command_line(
                r#""C:\Program Files\PowerShell\7\pwsh.exe" -File "C:\scripts\job.ps1""#,
                None
            ),
            r#""C:\Program Files\PowerShell\7\pwsh.exe" -File "C:\scripts\job.ps1""#
        );
        assert_eq!(
            build_command_line(r"C:\my scripts\job.ps1", Some("-Name test")),
            r#"powershell.exe -NoProfile -ExecutionPolicy Bypass -File "C:\my scripts\job.ps1" -Name test"#
        );
        assert_eq!(
            build_command_line(r#""C:\my scripts\job.ps1""#, None),
            r#"powershell.exe -NoProfile -ExecutionPolicy Bypass -File "C:\my scripts\job.ps1""#
        );
        assert_eq!(
            build_command_line(r#""C:\my scripts\job.ps1" -Name test"#, None),
            r#"powershell.exe -NoProfile -ExecutionPolicy Bypass -File "C:\my scripts\job.ps1" -Name test"#
        );
    }
}
