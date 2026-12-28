# ADR-0029: Webhooks of the hotfolder with `ureq` and `rustls` on `ring`

## Status
Accepted

## Date
2026-12-28

## Context
The hotfolder post action `webhook` (`docs/specs/hotfolder.md` 7.1) sends a `POST` with JSON to an address the administrator sets up, often `https`. ADR-0012 allows exactly this kind of network access: a target the user or administrator sets up, no other. Until now no crate of the workspace speaks HTTP. The choice has to fit the rules of the project:
- no CMake and no C toolchain beyond what the build already needs (`cc` for qpdf and libzint),
- licences from the list in `deny.toml`,
- certificates from the trust store of the system, because a webhook target in a print shop is often an MIS with a certificate of its own authority,
- blocking calls are fine: actions run in a thread of their own, never on the control thread.

## Decision
1. **`ureq` 3** (MIT or Apache-2.0) without default features, with `rustls-no-provider`, `platform-verifier` and `json`.
2. **`rustls` with the `ring` provider** (Apache-2.0 and ISC). `ring` builds with `cc` alone. The `aws-lc-rs` provider, which `rustls` now prefers, needs CMake or NASM on some systems and stays out. `rustls` marks `ring::default_provider` as deprecated because it lacks post-quantum key exchange; the one call site allows that warning with a reason.
3. **Roots from the system** through `rustls-platform-verifier` (`RootCerts::PlatformVerifier`): Windows certificate store, macOS keychain, the system bundle on Linux. No fixed bundle such as `webpki-roots`: it would miss in-house authorities. The verifier names `webpki-root-certs` (CDLA-Permissive-2.0) only for wasm32, which we never build; `deny.toml` allows that licence for this one crate.
4. Only `spork-automation` depends on it. The app, the session and the engine stay free of HTTP.

## Consequences
- Webhooks reach `http` and `https` targets with the certificates the service account trusts.
- A proxy set for the service account (`HTTPS_PROXY`, `HTTP_PROXY`, `NO_PROXY`) applies, as the administrator set it up. Redirects are not followed: a 3xx counts as failed, so the header never reaches another host.
- The header value comes from the environment variable `header_env` of the service and goes only into that request (spec 7.1, 10.2).
- Key exchange without post-quantum algorithms. That is acceptable for a status message within the print shop's network; when `ring` gains them or `aws-lc-rs` builds without CMake, the provider can change without touching the action code.

## Alternatives/Fallback
- `reqwest`: pulls in `tokio` and `hyper` for one blocking `POST`.
- Our own HTTP/1.1 over `std::net`: fine for `http`, but `https` needs TLS anyway.
- `native-tls`: OpenSSL on Linux, a system library the packages would have to bring along.
