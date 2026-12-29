// SPDX-License-Identifier: GPL-3.0-or-later

//! The Windows service (spec `hotfolder` 9.2): `service install|uninstall|start|stop` and the
//! service host the service control manager starts (`service host`).
//!
//! The service runs as `LocalService` with its own service SID, so the data folder can be
//! given to the service and not to everything that runs as `LocalService`. The administrator
//! can set another account in the service settings (network shares need one); the folder
//! rights follow the service SID and stay valid.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use spork_automation::ipc::{Address, OPERATORS_GROUP, account_sid};
use windows_service::service::{
    ServiceAccess, ServiceAction, ServiceActionType, ServiceControl, ServiceControlAccept,
    ServiceErrorControl, ServiceExitCode, ServiceFailureActions, ServiceFailureResetPeriod,
    ServiceInfo, ServiceSidType, ServiceStartType, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
use windows_service::{define_windows_service, service_dispatcher};
use windows_sys::Win32::Foundation::{ERROR_ALIAS_EXISTS, LocalFree};
use windows_sys::Win32::NetworkManagement::NetManagement::{
    LOCALGROUP_INFO_1, NERR_GroupExists, NetLocalGroupAdd,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1, SE_FILE_OBJECT,
    SetNamedSecurityInfoW,
};
use windows_sys::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, PROTECTED_DACL_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR,
};

use crate::{RunError, RunOptions, default_config, default_state_dir, run_until, sibling_cli};

/// The name of the service in the service control manager.
pub const SERVICE_NAME: &str = "SporkImposerHotfolder";
const DISPLAY_NAME: &str = "Spork Imposer Hotfolder";
const DESCRIPTION: &str = "Imposes the PDF files that arrive in the configured hotfolders.";
const ACCOUNT: &str = r"NT AUTHORITY\LocalService";
const OPERATORS_COMMENT: &str = "May watch and control the Spork Imposer hotfolder service.";
/// How long `start` and `stop` wait for the service.
const WAIT: Duration = Duration::from_secs(60);

fn wide(text: &str) -> Vec<u16> {
    OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn scm_error(what: &str, error: &windows_service::Error) -> RunError {
    let denied = matches!(error, windows_service::Error::Winapi(e)
        if e.kind() == std::io::ErrorKind::PermissionDenied);
    if denied {
        RunError::Io(format!(
            "{what}: access denied; run the command as administrator"
        ))
    } else {
        // `windows_service::Error` hides the system error behind "IO error in winapi call".
        match std::error::Error::source(error) {
            Some(cause) => RunError::Io(format!("{what}: {cause}")),
            None => RunError::Io(format!("{what}: {error}")),
        }
    }
}

/// The rights of the data folder: full for system and administrators, change for the service
/// SID, read for the operators (they read `owner.json`, spec 9.1).
#[must_use]
pub fn folder_sddl(service_sid: &str, operators_sid: Option<&str>) -> String {
    let mut sddl = format!("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1301bf;;;{service_sid})");
    if let Some(sid) = operators_sid {
        sddl.push_str(&format!("(A;OICI;FR;;;{sid})"));
    }
    sddl
}

/// Creates the local operators group; an existing group is fine.
#[allow(unsafe_code, reason = "NetLocalGroupAdd")]
fn create_operators_group() -> Result<(), RunError> {
    let mut name = wide(OPERATORS_GROUP);
    let mut comment = wide(OPERATORS_COMMENT);
    let info = LOCALGROUP_INFO_1 {
        lgrpi1_name: name.as_mut_ptr(),
        lgrpi1_comment: comment.as_mut_ptr(),
    };
    let mut bad_field = 0u32;
    // SAFETY: `info` points at NUL-terminated strings that live across the call.
    let status = unsafe {
        NetLocalGroupAdd(
            ptr::null(),
            1,
            (&raw const info).cast::<u8>(),
            &raw mut bad_field,
        )
    };
    if status == 0 || status == NERR_GroupExists || status == ERROR_ALIAS_EXISTS {
        Ok(())
    } else {
        Err(RunError::Io(format!(
            "cannot create the group \"{OPERATORS_GROUP}\" (error {status})"
        )))
    }
}

/// Gives `folder` the rights of [`folder_sddl`] (inherited by everything below it).
#[allow(unsafe_code, reason = "the security descriptor calls")]
fn protect_folder(folder: &Path, sddl: &str) -> Result<(), RunError> {
    let fail = |what: &str| {
        RunError::Io(format!(
            "{}: {what}: {}",
            folder.display(),
            std::io::Error::last_os_error()
        ))
    };
    let text = wide(sddl);
    let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: `text` is NUL-terminated; the descriptor is freed below.
    let converted = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text.as_ptr(),
            SDDL_REVISION_1,
            &raw mut descriptor,
            ptr::null_mut(),
        )
    };
    if converted == 0 {
        return Err(fail("cannot read the rights"));
    }
    let mut present = 0;
    let mut dacl: *mut ACL = ptr::null_mut();
    let mut defaulted = 0;
    // SAFETY: `descriptor` is valid until LocalFree below; `dacl` points into it.
    let got = unsafe {
        GetSecurityDescriptorDacl(
            descriptor,
            &raw mut present,
            &raw mut dacl,
            &raw mut defaulted,
        )
    };
    let path: Vec<u16> = folder
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let result = if got == 0 || present == 0 {
        Err(fail("no rights in the descriptor"))
    } else {
        // SAFETY: `path` is NUL-terminated, `dacl` is valid while `descriptor` lives.
        let status = unsafe {
            SetNamedSecurityInfoW(
                path.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                dacl,
                ptr::null(),
            )
        };
        if status == 0 {
            Ok(())
        } else {
            Err(RunError::Io(format!(
                "{}: cannot set the rights (error {status})",
                folder.display()
            )))
        }
    };
    // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW above.
    unsafe { LocalFree(descriptor) };
    result
}

/// Description, delayed start, service SID and restart after failures.
fn configure(service: &windows_service::service::Service) -> Result<(), RunError> {
    service
        .set_description(DESCRIPTION)
        .map_err(|e| scm_error("description", &e))?;
    service
        .set_delayed_auto_start(true)
        .map_err(|e| scm_error("delayed start", &e))?;
    service
        .set_config_service_sid_info(ServiceSidType::Unrestricted)
        .map_err(|e| scm_error("service SID", &e))?;
    let restart = ServiceAction {
        action_type: ServiceActionType::Restart,
        delay: Duration::from_secs(60),
    };
    service
        .update_failure_actions(ServiceFailureActions {
            reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(24 * 3600)),
            reboot_msg: None,
            command: None,
            actions: Some(vec![restart; 3]),
        })
        .map_err(|e| scm_error("restart after failures", &e))?;
    // The service also counts as failed when it stops with an error code (configuration,
    // owner lock), not only when it crashes.
    service
        .set_failure_actions_on_non_crash_failures(true)
        .map_err(|e| scm_error("restart after failures", &e))?;
    Ok(())
}

/// The operators group and the data folder with its rights; returns the configuration path.
fn prepare_data() -> Result<PathBuf, RunError> {
    create_operators_group()?;
    let config =
        default_config(true).ok_or_else(|| RunError::Io("%ProgramData% is not set".to_owned()))?;
    let state = default_state_dir(true)
        .ok_or_else(|| RunError::Io("%ProgramData% is not set".to_owned()))?;
    let data = config
        .parent()
        .ok_or_else(|| RunError::Io("no data folder".to_owned()))?;
    fs::create_dir_all(&state).map_err(|e| RunError::Io(format!("{}: {e}", state.display())))?;
    let service_sid = account_sid(&format!(r"NT SERVICE\{SERVICE_NAME}"))
        .ok_or_else(|| RunError::Io("the service SID is unknown".to_owned()))?;
    let operators = account_sid(OPERATORS_GROUP);
    protect_folder(data, &folder_sddl(&service_sid, operators.as_deref()))?;
    Ok(config)
}

/// Installs the service (as administrator): automatic delayed start, `LocalService`, its own
/// service SID, restart after a failure, the operators group and the data folder.
///
/// # Errors
/// No administrator rights, the service exists already, or a step fails.
pub fn install() -> Result<String, RunError> {
    let exe = std::env::current_exe()
        .map_err(|e| RunError::Io(format!("cannot find this program: {e}")))?;
    let manager = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )
    .map_err(|e| scm_error("service control manager", &e))?;
    let info = ServiceInfo {
        name: OsString::from(SERVICE_NAME),
        display_name: OsString::from(DISPLAY_NAME),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: exe,
        launch_arguments: vec![OsString::from("service"), OsString::from("host")],
        dependencies: Vec::new(),
        account_name: Some(OsString::from(ACCOUNT)),
        account_password: None,
    };
    let service = manager
        .create_service(
            &info,
            // Restart actions need START on the handle (ChangeServiceConfig2W); DELETE takes
            // the service away again when a later step fails.
            ServiceAccess::CHANGE_CONFIG
                | ServiceAccess::QUERY_STATUS
                | ServiceAccess::START
                | ServiceAccess::DELETE,
        )
        .map_err(|e| scm_error("cannot install the service", &e))?;
    let config = configure(&service)
        .and_then(|()| prepare_data())
        .inspect_err(|_| {
            let _ = service.delete();
        })?;
    let mut text = format!(
        "Installed the service {SERVICE_NAME} ({DISPLAY_NAME}).\n\
         Configuration: {}\nControl address: {}\n",
        config.display(),
        Address::service()
    );
    if !config.exists() {
        text.push_str("Write the configuration, then: spork-hotfolderd service start\n");
    }
    text.push_str(&format!(
        "Users who may control the service belong in the group \"{OPERATORS_GROUP}\".\n"
    ));
    Ok(text)
}

fn wait_for(
    service: &windows_service::service::Service,
    want: ServiceState,
) -> Result<ServiceStatus, RunError> {
    let mut waited = Duration::ZERO;
    loop {
        let status = service
            .query_status()
            .map_err(|e| scm_error("service state", &e))?;
        if status.current_state == want {
            return Ok(status);
        }
        if want == ServiceState::Running && status.current_state == ServiceState::Stopped {
            let state = default_state_dir(true)
                .map(|dir| dir.join("logs").join("service.log").display().to_string())
                .unwrap_or_default();
            return Err(RunError::Io(format!(
                "the service stopped while starting ({:?}); see {state}",
                status.exit_code
            )));
        }
        if waited >= WAIT {
            return Err(RunError::Io(format!(
                "the service is still {:?} after {} s",
                status.current_state,
                WAIT.as_secs()
            )));
        }
        thread::sleep(Duration::from_millis(250));
        waited += Duration::from_millis(250);
    }
}

fn open(access: ServiceAccess) -> Result<windows_service::service::Service, RunError> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
        .map_err(|e| scm_error("service control manager", &e))?;
    manager
        .open_service(SERVICE_NAME, access)
        .map_err(|e| scm_error(&format!("service {SERVICE_NAME}"), &e))
}

/// Stops and removes the service; the group and the data folder stay.
///
/// # Errors
/// No administrator rights, no such service, or it does not stop.
pub fn uninstall() -> Result<String, RunError> {
    let service = open(ServiceAccess::QUERY_STATUS | ServiceAccess::STOP | ServiceAccess::DELETE)?;
    let status = service
        .query_status()
        .map_err(|e| scm_error("service state", &e))?;
    if status.current_state != ServiceState::Stopped {
        let _ = service.stop();
        wait_for(&service, ServiceState::Stopped)?;
    }
    service
        .delete()
        .map_err(|e| scm_error("cannot remove the service", &e))?;
    Ok(format!(
        "Removed the service {SERVICE_NAME}. The group \"{OPERATORS_GROUP}\" and the data \
         folder stay.\n"
    ))
}

/// Starts the service and waits until it runs.
///
/// # Errors
/// No rights, no such service, or it stops while starting.
pub fn start() -> Result<String, RunError> {
    let service = open(ServiceAccess::QUERY_STATUS | ServiceAccess::START)?;
    service
        .start::<&OsStr>(&[])
        .map_err(|e| scm_error("cannot start the service", &e))?;
    wait_for(&service, ServiceState::Running)?;
    Ok(format!("The service {SERVICE_NAME} runs.\n"))
}

/// Stops the service and waits until it has stopped.
///
/// # Errors
/// No rights, no such service, or it does not stop.
pub fn stop() -> Result<String, RunError> {
    let service = open(ServiceAccess::QUERY_STATUS | ServiceAccess::STOP)?;
    service
        .stop()
        .map_err(|e| scm_error("cannot stop the service", &e))?;
    wait_for(&service, ServiceState::Stopped)?;
    Ok(format!("The service {SERVICE_NAME} has stopped.\n"))
}

define_windows_service!(ffi_service_main, service_main);

/// Hands the process to the service control manager; returns when the service has stopped.
///
/// # Errors
/// The program was not started by the service control manager.
pub fn host() -> Result<(), RunError> {
    service_dispatcher::start(SERVICE_NAME, ffi_service_main).map_err(|e| {
        RunError::Usage(format!(
            "`service host` is for the service control manager ({e}); use `service start`"
        ))
    })
}

fn status(state: ServiceState, exit_code: ServiceExitCode, wait: Duration) -> ServiceStatus {
    ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: state,
        controls_accepted: if state == ServiceState::Running {
            ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN
        } else {
            ServiceControlAccept::empty()
        },
        exit_code,
        checkpoint: 0,
        wait_hint: wait,
        process_id: None,
    }
}

fn service_main(_arguments: Vec<OsString>) {
    let (sender, stop) = channel();
    let handler = move |event| match event {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            let _ = sender.send(());
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let Ok(handle) = service_control_handler::register(SERVICE_NAME, handler) else {
        return;
    };
    let _ = handle.set_service_status(status(
        ServiceState::StartPending,
        ServiceExitCode::NO_ERROR,
        Duration::from_secs(30),
    ));
    let result = default_config(true)
        .ok_or_else(|| RunError::Io("%ProgramData% is not set".to_owned()))
        .and_then(|config| {
            run_until(
                &RunOptions {
                    config,
                    service: true,
                    address: Address::service(),
                    cli: sibling_cli(),
                    library_dirs: Vec::new(),
                    no_user_library: true,
                    log_to_stderr: false,
                },
                &stop,
                || {
                    let _ = handle.set_service_status(status(
                        ServiceState::Running,
                        ServiceExitCode::NO_ERROR,
                        Duration::ZERO,
                    ));
                },
            )
        });
    let exit_code = match &result {
        Ok(()) => ServiceExitCode::NO_ERROR,
        Err(error) => {
            tracing::error!("hotfolder service: {}", error.message());
            ServiceExitCode::ServiceSpecific(u32::from(error.exit_code()))
        }
    };
    let _ = handle.set_service_status(status(ServiceState::Stopped, exit_code, Duration::ZERO));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_folder_belongs_to_the_service_and_is_readable_for_operators() {
        let sddl = folder_sddl("S-1-5-80-1", Some("S-1-5-21-9"));
        assert!(sddl.starts_with("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"));
        assert!(sddl.contains("(A;OICI;0x1301bf;;;S-1-5-80-1)"));
        assert!(sddl.ends_with("(A;OICI;FR;;;S-1-5-21-9)"));
        assert!(!folder_sddl("S-1-5-80-1", None).contains("FR"));
    }
}
