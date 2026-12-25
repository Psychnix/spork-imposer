// SPDX-License-Identifier: GPL-3.0-or-later

//! Processes of this computer and the version of its system.

/// Whether the process `pid` of this computer still runs. In doubt, e.g. for a process of
/// another user, it does: what a running program holds must not be taken from it.
#[cfg(unix)]
#[must_use]
pub fn is_running(pid: u32) -> bool {
    let Some(pid) = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    else {
        return true;
    };
    // Signal 0: nothing is sent, the system only says whether it could be.
    rustix::process::test_kill_process(pid) != Err(rustix::io::Errno::SRCH)
}

/// Whether the process `pid` of this computer still runs. In doubt it does.
#[cfg(windows)]
#[must_use]
#[allow(unsafe_code, reason = "the Win32 calls that ask about a process")]
pub fn is_running(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_INVALID_PARAMETER, GetLastError, STILL_ACTIVE,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: the handle is checked before use and closed once; `code` outlives the call.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            // There is no process with this number; anything else, such as no access, is doubt.
            return GetLastError() != ERROR_INVALID_PARAMETER;
        }
        let mut code = 0;
        let asked = GetExitCodeProcess(process, &raw mut code);
        CloseHandle(process);
        asked == 0 || code == STILL_ACTIVE.cast_unsigned()
    }
}

/// Name and version of the system, for crash files.
#[cfg(unix)]
#[must_use]
pub fn os_version() -> String {
    let name = rustix::system::uname();
    let kernel = format!(
        "{} {}",
        name.sysname().to_string_lossy(),
        name.release().to_string_lossy()
    );
    let distribution = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|line| line.strip_prefix("PRETTY_NAME="))
                .map(|value| value.trim_matches('"').to_owned())
        });
    match distribution {
        Some(distribution) => format!("{distribution}, {kernel}"),
        None => kernel,
    }
}

/// Name and version of the system, for crash files.
#[cfg(windows)]
#[must_use]
#[allow(
    unsafe_code,
    reason = "the call that gives the real version of Windows"
)]
pub fn os_version() -> String {
    use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
    // SAFETY: the structure is a plain block of numbers with its size set, as the call asks.
    unsafe {
        let mut info: OSVERSIONINFOW = std::mem::zeroed();
        info.dwOSVersionInfoSize = u32::try_from(size_of::<OSVERSIONINFOW>()).unwrap_or(0);
        if RtlGetVersion(&raw mut info) != 0 {
            return "Windows".to_owned();
        }
        format!(
            "Windows {}.{}.{}",
            info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_runs_and_an_ended_one_does_not() {
        assert!(is_running(std::process::id()));
        let exe = std::env::current_exe().expect("the test program");
        let mut child = std::process::Command::new(exe)
            .arg("--help")
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("a child");
        let pid = child.id();
        child.wait().expect("it ends");
        assert!(!is_running(pid));
        assert!(!os_version().is_empty());
    }
}
