# ADR-0030: IPC of the hotfolder service with std sockets and Win32 pipes, `ctrlc` and `tracing-subscriber`

## Status
Accepted

## Date
2026-12-29

## Context
The hotfolder service (`docs/specs/hotfolder.md` 10.1) speaks JSON-RPC with one message per line to the app, the CLI and the tray: over a Unix socket on Linux and macOS and over a Named Pipe on Windows. Only the account of the service, administrators and (for the system service) one group may connect. The process `spork-hotfolderd run`, also started as `spork hotfolder run`, has to end cleanly on Ctrl+C and SIGTERM and write a service log (spec 10.2). The rules of the project apply:
- no async runtime for a handful of local connections,
- licences from the list in `deny.toml`,
- `unsafe_code = "deny"` with local, explained exceptions only,
- no network access: the pipe refuses remote clients.

## Decision
1. **Unix sockets from `std::os::unix::net`.** Access through the file modes: folder 0700 and socket 0600 for a user, 0770 and 0660 for the service. A stale socket is replaced; a live one or another file at the path keeps the server from starting.
2. **Named Pipes through `windows-sys`** (already a dependency, MIT or Apache-2.0), with the features `Win32_System_Pipes`, `Win32_System_IO`, `Win32_Storage_FileSystem` and `Win32_Security_Authorization`. Synchronous, byte mode, `PIPE_REJECT_REMOTE_CLIENTS`, the first instance with `FILE_FLAG_FIRST_PIPE_INSTANCE`, and a protected DACL `D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)`. Two `unsafe` functions (create an instance, wait for a client) carry an `allow` with a reason. Clients open the pipe with the `std` file API and `SECURITY_IDENTIFICATION`, so the server cannot act as the client. The operators group of the system service follows with the service installation (M12d3).
3. **One thread per connection**, calls in order; after `subscribe` the connection carries only notifications. A message to the service has at most 1 MB, an answer or notification at most 16 MB.
4. **`ctrlc` 3** (MIT or Apache-2.0) with the feature `termination` for Ctrl+C on all systems, SIGTERM and SIGHUP on Unix, and the console close events on Windows. The handler only sends on a channel; the main thread stops the IPC server and the runtime.
5. **`tracing-subscriber` 0.3** (MIT) without default features, with `fmt` and `std`: plain lines without colour into `<state_dir>/logs/service.log` (rolled over by the runtime's own `ServiceLog`), in the foreground also on stderr.
6. `spork-hotfolderd` is a library and a program. The library puts the service together; `spork-cli` uses it for `spork hotfolder run`. The app and the engine do not depend on it.

## Consequences
- The service runs without `tokio`; the number of threads grows with the open connections, which are few and local.
- Access control rests on the file system and on the DACL of the pipe, not on a check of the peer in the code.
- `spork-cli` now builds the IPC server and the runtime in. The binary grows a little and stays free of PDF libraries.

## Alternatives/Fallback
- `interprocess` or `tokio` with named pipes: more dependencies, async runtime for a few connections.
- TCP on localhost: reachable by every local account and harder to protect; refused.
- `signal-hook` for SIGTERM plus our own console handler on Windows: two code paths where `ctrlc` gives one.
- `tracing-appender` for the file: it rotates by time, the spec asks for size (10 × 10 MB), which `ServiceLog` already does.
