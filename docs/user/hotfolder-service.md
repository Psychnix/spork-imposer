<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Running the hotfolders as a service

The hotfolder service `spork-hotfolderd` watches the folders of a `hotfolders.toml` and imposes every file that arrives there, without the app being open. This page explains how to install it on each system. The configuration file itself is described in `docs/specs/hotfolder.md`, section 3.

The service and the app talk over a local control address (a named pipe on Windows, a Unix socket elsewhere). Only the service account, administrators and the members of the operators group may use it. Nothing is reachable over the network.

| System | How it runs | Configuration | State (journal, logs) | Control address |
|---|---|---|---|---|
| Windows | Windows service `SporkImposerHotfolder` | `%ProgramData%\Spork Imposer\hotfolders.toml` | `%ProgramData%\Spork Imposer\state` | `\\.\pipe\spork-imposer-hotfolder` |
| Linux (system) | systemd unit `spork-hotfolderd.service` | `/etc/spork-imposer/hotfolders.toml` | `/var/lib/spork-imposer` | `/run/spork-imposer/hotfolder.sock` |
| Linux (user) | systemd user unit | `~/.config/spork-imposer/hotfolders.toml` | `~/.local/share/spork-imposer/state` | `$XDG_RUNTIME_DIR/spork-imposer/hotfolder.sock` |
| macOS | LaunchAgent `spork-imposer.hotfolderd` | `~/Library/Application Support/spork-imposer/hotfolders.toml` | `~/Library/Application Support/spork-imposer/state` | `$TMPDIR/spork-imposer/hotfolder.sock` |

On every system, `spork-hotfolderd status` shows whether the service runs and what its hotfolders do. The service log is `logs/service.log` in the state folder. The service checks the configuration when it starts; a file with errors stops it, and the findings are in the log. To see them directly, stop the service and run it once in a console with the same places: `spork-hotfolderd run --service` (end it with Ctrl+C).

`spork-hotfolderd` needs the `spork` program in the same folder: every job runs as `spork impose`.

## Windows

Windows is the main system for the service, with the hotfolders on SMB shares.

### Install

Open a command prompt as administrator in the folder that holds `spork-hotfolderd.exe` and `spork.exe`, then run:

```
spork-hotfolderd service install
```

This does the following:

- It registers the service `SporkImposerHotfolder` ("Spork Imposer Hotfolder") with automatic delayed start.
- It runs the service as `LocalService` with its own service SID.
- It restarts the service up to three times after a failure, 60 s apart.
- It creates the local group **Spork Imposer Operators**.
- It creates `%ProgramData%\Spork Imposer` and its `state` folder. Only system, administrators and the service may change them; the operators may read them.

Then write `%ProgramData%\Spork Imposer\hotfolders.toml` and start the service:

```
spork-hotfolderd service start
```

`service start` waits until the service runs. If it stops while starting, the reason is in `%ProgramData%\Spork Imposer\state\logs\service.log`. You can also start and stop the service in the Services console (`services.msc`).

### Hotfolders on network shares

`LocalService` has no rights on other computers. For hotfolders on SMB shares, the service needs an account that may read and write those shares:

1. Create a domain account (or a local account with the same name and password on the file server) for the service. It needs no administrator rights.
2. Give this account change rights on the input, output, error and done folders of the shares (share permissions and NTFS permissions).
3. In `services.msc`, open "Spork Imposer Hotfolder" › Log On › "This account", enter the account and its password, and restart the service.

The rights on `%ProgramData%\Spork Imposer` belong to the service SID (`NT SERVICE\SporkImposerHotfolder`), not to the account. They stay valid when you change the account.

Use UNC paths (`\\server\share\in`) in `hotfolders.toml`, not mapped drive letters. A service does not see the drive letters of a logged-on user, so a folder on a mapped drive is missing for the service.

### Who may control the service

Administrators may always connect. Other users must be in the operators group:

```
net localgroup "Spork Imposer Operators" DOMAIN\user /add
```

The membership takes effect at the user's next sign-in. Members can connect to the service, with the Automation workspace of the app or with `spork-hotfolderd status`. Starting and stopping the service itself stays with administrators (Windows asks for administrator rights).

### Update and uninstall

To update, stop the service, replace the programs and start it again. To remove the service, run as administrator:

```
spork-hotfolderd service uninstall
```

This stops and removes the service. The operators group and `%ProgramData%\Spork Imposer` (configuration, journal, logs) stay. Delete them by hand if they are no longer needed:

```
net localgroup "Spork Imposer Operators" /delete
```

## Linux: system service (systemd)

The files are in `packaging/linux/` of the source tree. The paths below assume the programs in `/usr/local/bin`; if they are elsewhere, change `ExecStart=` in the unit.

### Install

1. Create the account and group `spork-imposer`. Either copy the sysusers file and apply it:

   ```
   sudo install -m 644 spork-imposer.sysusers /usr/lib/sysusers.d/spork-imposer.conf
   sudo systemd-sysusers
   ```

   Or create the account by hand:

   ```
   sudo useradd --system --home-dir /var/lib/spork-imposer --shell /usr/sbin/nologin spork-imposer
   ```

2. Install the unit:

   ```
   sudo install -m 644 spork-hotfolderd.service /etc/systemd/system/
   sudo systemctl daemon-reload
   ```

3. Write `/etc/spork-imposer/hotfolders.toml`. The folder belongs to root. If operators should save the configuration from the app, give the group write rights:

   ```
   sudo install -d -o root -g spork-imposer -m 2775 /etc/spork-imposer
   ```

4. Make the hotfolder folders writable for the service (see the next section), then start it:

   ```
   sudo systemctl enable --now spork-hotfolderd
   ```

### Folders and network mounts

The unit protects the system (`ProtectSystem=strict`, `ProtectHome=yes`): the service may only write its state folder, its socket folder and `/etc/spork-imposer`. List every hotfolder folder in a drop-in:

```
sudo systemctl edit spork-hotfolderd
```

```
[Service]
ReadWritePaths=/srv/hotfolders
# For folders below /home:
# ProtectHome=no
```

The account `spork-imposer` (or its group) needs read and write rights on these folders.

For SMB shares, mount them with the account of the service, for example in `/etc/fstab`:

```
//server/hotfolders  /srv/hotfolders  cifs  credentials=/etc/spork-imposer/smb.cred,uid=spork-imposer,gid=spork-imposer,file_mode=0660,dir_mode=0770,_netdev  0  0
```

Keep the credentials file readable by root only (`chmod 600`). For NFS, the numeric user and group IDs must match on the server. Network file systems often deliver no change events; the service then finds new files by polling (`poll_seconds` in the configuration). Add `After=remote-fs.target` (already in the unit) so that the mounts exist before the service starts.

### Who may control the service

The socket `/run/spork-imposer/hotfolder.sock` has mode `0660` and the group `spork-imposer`. Users in this group may connect:

```
sudo usermod -aG spork-imposer alice
```

Starting and stopping stays with root: `sudo systemctl start|stop|restart spork-hotfolderd`. `journalctl -u spork-hotfolderd` shows what the service wrote to stderr; its own log is `/var/lib/spork-imposer/logs/service.log`.

## Linux: user service

For one user, without root rights:

```
mkdir -p ~/.config/systemd/user
cp spork-hotfolderd.user.service ~/.config/systemd/user/spork-hotfolderd.service
systemctl --user daemon-reload
systemctl --user enable --now spork-hotfolderd
```

It uses the configuration of the user (`~/.config/spork-imposer/hotfolders.toml`, the same file the app edits). To keep it running after logout: `sudo loginctl enable-linger <user>`.

## macOS: LaunchAgent

The LaunchAgent runs the service for the signed-in user, with the configuration of the app. Copy the plist from `packaging/macos/`, change the program path if it is not `/usr/local/bin/spork-hotfolderd`, and load it:

```
cp spork-imposer.hotfolderd.plist ~/Library/LaunchAgents/
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/spork-imposer.hotfolderd.plist
```

Stop and start it with:

```
launchctl bootout gui/$(id -u)/spork-imposer.hotfolderd
launchctl kickstart gui/$(id -u)/spork-imposer.hotfolderd
```

launchd restarts the service if it ends with an error. For folders on SMB shares, connect the share in Finder and choose "Connect automatically at login" in the login items, so that the folders exist when the service starts. Network shares often deliver no change events; the service then polls.

A LaunchDaemon (independent of a signed-in user) is possible with `spork-hotfolderd run --service`. It uses `/Library/Application Support/Spork Imposer/hotfolders.toml` and the socket `/var/run/spork-imposer/hotfolder.sock`. Because `/var/run` belongs to root and is emptied at every start, the daemon must run as root to create its socket folder. Only root and the group of the daemon may then connect.

## From the app

The status bar shows the field "Hot folder" with the state of the service once a service answered or the Automation workspace was opened: watching, paused, error or not connected. A click opens the Automation workspace, also without an open job. While no service answers, the app tries again every 10 seconds.

- **Start service** and **Stop service** (menu Automation) start and stop the installed service: on Windows the system asks for administrator rights; on Linux the app runs `systemctl --user start|stop spork-hotfolderd` for the user service; on macOS it loads and starts the LaunchAgent with `launchctl`. For the system service on Linux and for a LaunchDaemon the app shows the command for an administrator, with a button to copy it.
- **Run in the app** runs the hot folders of `hotfolders.toml` in your user configuration folder inside the app, without a service (an empty configuration is created when there is none). They stop when the app closes or with **Stop service**. This needs that no service runs the same configuration.

## Notification area

`spork-tray` shows the hot folders as a symbol in the notification area of your desktop (`spork-hotfolderd tray` does the same from a terminal). It asks the service every two seconds: first the system service, then your user service.

- **Symbol and tooltip:** ready, working (jobs wait or run), error (an input folder cannot be read, or a job failed since you last opened the menu), not connected.
- **Menu:** the state and one line per hot folder, then **Open Spork Imposer** (starts the app at the Automation workspace, or switches a running app there), **Pause all** or **Resume all**, **Open log folder** and **Quit** (ends only the symbol; the service keeps running).
- **Notifications:** a job that fails shows a system notification. On Linux this needs a notification service of the desktop.

In the Automation workspace, the panel Hot folders has the section **Notification area** at the bottom:

- **Show in the notification area at login** writes an autostart entry that starts `spork-tray` next to the app: the value "Spork Imposer" under `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run` on Windows, `~/Library/LaunchAgents/spork-imposer.tray.plist` on macOS, and `~/.config/autostart/spork-imposer-tray.desktop` on Linux. Turning it off removes the entry. The symbol appears at your next login; to see it now, start `spork-tray` once.
- **Notify me of new errors** writes `notifications = true` or `false` to `tray.toml` in your user configuration folder. A running symbol uses the change for the next error.

If the app says that the program for the notification area is missing, `spork-tray` is not installed next to the app.

## Troubleshooting

| Symptom | Cause and remedy |
|---|---|
| `service install`: access denied | Run the command prompt as administrator. |
| The service stops right after the start | Read `logs/service.log` in the state folder, or run `spork-hotfolderd run --service` once in a console. Common causes: the configuration has errors, a folder does not exist or the account has no rights on it. |
| `E_HF_OWNED` | Another process (the app with "Run in the app", `spork hotfolder run`) already runs this configuration. Stop it first. |
| `status`: service not reachable | The service does not run, or your account is not allowed to connect (operators group, then sign in again). |
| Files on a share are found late | No change events on the share: lower `poll_seconds`. |
