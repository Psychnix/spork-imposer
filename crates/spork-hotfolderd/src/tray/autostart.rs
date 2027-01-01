// SPDX-License-Identifier: GPL-3.0-or-later

//! Starting the notification area when the user logs in (spec 11.2): the value `Run` in the
//! registry of the user under Windows, a LaunchAgent under macOS, an XDG autostart file under
//! Linux. Each entry starts `spork-tray` next to the app, which shows the notification area
//! without a console window.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The program the entry starts: the notification area without a console window.
#[must_use]
pub fn tray_program(dir: &Path) -> PathBuf {
    dir.join(if cfg!(windows) {
        "spork-tray.exe"
    } else {
        "spork-tray"
    })
}

/// Where the entry of the user lies.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    /// A file: the LaunchAgent (macOS) or the XDG autostart file (other systems).
    File(PathBuf),
    /// A value under `HKEY_CURRENT_USER` (Windows).
    #[cfg(windows)]
    Registry {
        /// The key below `HKEY_CURRENT_USER`.
        key: String,
        /// The name of the value.
        value: String,
    },
}

/// The autostart entry of the notification area for one program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Autostart {
    place: Place,
    program: PathBuf,
}

impl Autostart {
    /// The entry of the user that starts `spork-tray` in `dir` (the folder of the app), or
    /// `None` where the place cannot be found (no home folder).
    #[must_use]
    pub fn for_user(dir: &Path) -> Option<Self> {
        let program = tray_program(dir);
        #[cfg(windows)]
        {
            Some(Self::in_registry(
                r"Software\Microsoft\Windows\CurrentVersion\Run",
                "Spork Imposer",
                program,
            ))
        }
        #[cfg(not(windows))]
        {
            let home = std::env::var_os("HOME")
                .filter(|h| !h.is_empty())
                .map(PathBuf::from);
            let file = if cfg!(target_os = "macos") {
                home?
                    .join("Library")
                    .join("LaunchAgents")
                    .join(format!("{LABEL}.plist"))
            } else {
                let config = std::env::var_os("XDG_CONFIG_HOME")
                    .filter(|c| !c.is_empty())
                    .map(PathBuf::from)
                    .or_else(|| home.map(|h| h.join(".config")))?;
                config.join("autostart").join("spork-imposer-tray.desktop")
            };
            Some(Self::in_file(file, program))
        }
    }

    /// An entry in the file `path` (a LaunchAgent under macOS, an XDG autostart file
    /// elsewhere) that starts `program`.
    #[must_use]
    pub fn in_file(path: PathBuf, program: PathBuf) -> Self {
        Self {
            place: Place::File(path),
            program,
        }
    }

    /// An entry in the value `value` of `key` below `HKEY_CURRENT_USER` that starts `program`.
    #[cfg(windows)]
    #[must_use]
    pub fn in_registry(key: &str, value: &str, program: PathBuf) -> Self {
        Self {
            place: Place::Registry {
                key: key.to_owned(),
                value: value.to_owned(),
            },
            program,
        }
    }

    /// The program the entry starts.
    #[must_use]
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// Whether the entry is there.
    ///
    /// # Errors
    /// The file or the registry cannot be read.
    pub fn is_on(&self) -> io::Result<bool> {
        match &self.place {
            Place::File(path) => path.try_exists(),
            #[cfg(windows)]
            Place::Registry { key, value } => registry::exists(key, value),
        }
    }

    /// Writes the entry (`on`) or removes it. Removing an entry that is not there is no
    /// error.
    ///
    /// # Errors
    /// The file or the registry cannot be written.
    pub fn set(&self, on: bool) -> io::Result<()> {
        match &self.place {
            Place::File(path) => {
                if on {
                    if let Some(parent) = path.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    let text = if cfg!(target_os = "macos") {
                        launch_agent(&self.program)
                    } else {
                        desktop_entry(&self.program)
                    };
                    let part = path.with_extension("part");
                    fs::write(&part, text)?;
                    fs::rename(&part, path)
                } else {
                    match fs::remove_file(path) {
                        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                        other => other,
                    }
                }
            }
            #[cfg(windows)]
            Place::Registry { key, value } => {
                if on {
                    registry::set(key, value, &run_command(&self.program))
                } else {
                    registry::remove(key, value)
                }
            }
        }
    }
}

/// The label of the LaunchAgent, next to `spork-imposer.hotfolderd` of the service.
const LABEL: &str = "spork-imposer.tray";

/// The XDG autostart file that starts `program` (Desktop Entry Specification).
#[must_use]
pub fn desktop_entry(program: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Spork Imposer\n\
         Comment=Hot folder status in the notification area\nExec={}\nTerminal=false\n\
         NoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
        exec_argument(&program.to_string_lossy())
    )
}

/// `text` as one argument of the `Exec` key: quoted, with `"`, `` ` ``, `$` and `\` escaped,
/// and `%` doubled (field codes). Then the escapes of a string value: `\` doubled again.
fn exec_argument(text: &str) -> String {
    let mut quoted = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                quoted.push('\\');
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted.replace('\\', "\\\\")
}

/// The LaunchAgent that starts `program` when the user logs in.
#[must_use]
pub fn launch_agent(program: &Path) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n\
         \t<key>Label</key>\n\t<string>{LABEL}</string>\n\
         \t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>{}</string>\n\t</array>\n\
         \t<key>RunAtLoad</key>\n\t<true/>\n\
         \t<key>ProcessType</key>\n\t<string>Interactive</string>\n\
         </dict>\n</plist>\n",
        xml_text(&program.to_string_lossy())
    )
}

fn xml_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The command line of the value `Run`: the program in quotes.
#[must_use]
pub fn run_command(program: &Path) -> String {
    format!("\"{}\"", program.display())
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "RegGetValueW, RegSetKeyValueW and RegDeleteKeyValueW with owned wide strings"
)]
mod registry {
    use std::io;
    use std::ptr;
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    fn error(code: u32) -> io::Error {
        io::Error::from_raw_os_error(i32::try_from(code).unwrap_or(i32::MAX))
    }

    pub fn exists(key: &str, value: &str) -> io::Result<bool> {
        let (key, value) = (wide(key), wide(value));
        let mut size = 0u32;
        // SAFETY: both names end with NUL and outlive the call; no data is read, only its size.
        let code = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ,
                ptr::null_mut(),
                ptr::null_mut(),
                &raw mut size,
            )
        };
        match code {
            ERROR_SUCCESS => Ok(true),
            ERROR_FILE_NOT_FOUND => Ok(false),
            other => Err(error(other)),
        }
    }

    pub fn set(key: &str, value: &str, data: &str) -> io::Result<()> {
        let (key, value, data) = (wide(key), wide(value), wide(data));
        let bytes = u32::try_from(data.len() * 2).map_err(|_| error(87))?;
        // SAFETY: the names end with NUL, `data` holds `bytes` bytes ending with NUL, and all
        // of them outlive the call.
        let code = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                REG_SZ,
                data.as_ptr().cast(),
                bytes,
            )
        };
        if code == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(error(code))
        }
    }

    pub fn remove(key: &str, value: &str) -> io::Result<()> {
        let (key, value) = (wide(key), wide(value));
        // SAFETY: both names end with NUL and outlive the call.
        let code = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr()) };
        match code {
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
            other => Err(error(other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_desktop_entry_quotes_the_program_as_one_argument() {
        let text = desktop_entry(Path::new("/opt/Spork Imposer/spork-tray"));
        assert!(text.starts_with("[Desktop Entry]\nType=Application\n"));
        assert!(text.contains("\nExec=\"/opt/Spork Imposer/spork-tray\"\n"));
        assert!(text.contains("\nTerminal=false\n"));
        // Reserved characters are escaped for the Exec key and again for the string value.
        let text = desktop_entry(Path::new("/home/a/100% $x \"y\"/spork-tray"));
        assert!(
            text.contains("Exec=\"/home/a/100%% \\\\$x \\\\\"y\\\\\"/spork-tray\"\n"),
            "{text}"
        );
    }

    #[test]
    fn the_launch_agent_runs_the_program_at_login() {
        let text = launch_agent(Path::new("/Applications/A&B <x>.app/spork-tray"));
        assert!(text.contains("<string>spork-imposer.tray</string>"));
        assert!(text.contains("<string>/Applications/A&amp;B &lt;x&gt;.app/spork-tray</string>"));
        assert!(text.contains("<key>RunAtLoad</key>\n\t<true/>"));
    }

    #[test]
    fn the_run_value_quotes_the_program() {
        assert_eq!(
            run_command(Path::new(r"C:\Program Files\Spork\spork-tray.exe")),
            r#""C:\Program Files\Spork\spork-tray.exe""#
        );
    }

    #[test]
    fn an_entry_in_a_file_is_written_and_removed() {
        let dir = tempfile::tempdir().expect("temporary folder");
        let path = dir
            .path()
            .join("autostart")
            .join("spork-imposer-tray.desktop");
        let entry = Autostart::in_file(path.clone(), PathBuf::from("/opt/spork/spork-tray"));
        assert!(!entry.is_on().expect("read"));
        entry
            .set(false)
            .expect("removing a missing entry is no error");
        entry.set(true).expect("write");
        assert!(entry.is_on().expect("read"));
        let text = fs::read_to_string(&path).expect("entry");
        let expected = if cfg!(target_os = "macos") {
            launch_agent(Path::new("/opt/spork/spork-tray"))
        } else {
            desktop_entry(Path::new("/opt/spork/spork-tray"))
        };
        assert_eq!(text, expected);
        assert!(!path.with_extension("part").exists());
        entry.set(false).expect("remove");
        assert!(!entry.is_on().expect("read"));
    }

    #[test]
    fn the_entry_starts_the_tray_program_next_to_the_app() {
        let dir = Path::new("/opt/spork");
        let program = tray_program(dir);
        assert_eq!(program.parent(), Some(dir));
        let name = program.file_name().and_then(|n| n.to_str());
        assert_eq!(
            name,
            Some(if cfg!(windows) {
                "spork-tray.exe"
            } else {
                "spork-tray"
            })
        );
    }

    #[cfg(windows)]
    #[test]
    fn an_entry_in_the_registry_is_written_and_removed() {
        let key = r"Software\Spork Imposer Tests\Run";
        let entry = Autostart::in_registry(key, "tray", PathBuf::from(r"C:\Spork\spork-tray.exe"));
        entry
            .set(false)
            .expect("removing a missing entry is no error");
        assert!(!entry.is_on().expect("read"));
        entry.set(true).expect("write");
        assert!(entry.is_on().expect("read"));
        entry.set(false).expect("remove");
        assert!(!entry.is_on().expect("read"));
    }
}
