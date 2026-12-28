// SPDX-License-Identifier: GPL-3.0-or-later

//! The `POST` of the post action `webhook` (spec `hotfolder` 7.1, ADR-0029).
//!
//! A call is tried three times with the pauses in [`PAUSES`]. The value of the extra header is a
//! secret. It goes into the request and nowhere else: no error message and no `Debug` output
//! contains it. Redirects are not followed, so the request reaches only the configured address.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

/// What one webhook call sends.
pub struct Request<'a> {
    /// Target address, `http` or `https`.
    pub url: &'a str,
    /// Extra header: name and value. The value is a secret.
    pub header: Option<(&'a str, String)>,
    /// Sent as JSON.
    pub body: &'a serde_json::Value,
    /// Limit for one attempt.
    pub timeout: Duration,
}

impl fmt::Debug for Request<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let header = self.header.as_ref().map(|(name, _)| (*name, "<redacted>"));
        f.debug_struct("Request")
            .field("url", &self.url)
            .field("header", &header)
            .field("body", &self.body)
            .field("timeout", &self.timeout)
            .finish()
    }
}

/// Pauses between the three attempts: 5 s, then 30 s.
pub const PAUSES: [Duration; 2] = [Duration::from_secs(5), Duration::from_secs(30)];

/// Sends the `POST` up to three times.
///
/// `pause` is called with each pause; it returns `false` to give up, such as on a stop, and no
/// further attempt is made. A status of 300 or more and a transport error count as a failed
/// attempt.
///
/// # Errors
///
/// Returns the message of the third failed attempt.
pub fn send(request: &Request<'_>, pause: &dyn Fn(Duration) -> bool) -> Result<u16, String> {
    let agent = agent(request.timeout);
    let mut result = attempt(&agent, request);
    for wait in PAUSES {
        if result.is_ok() || !pause(wait) {
            break;
        }
        result = attempt(&agent, request);
    }
    result
}

/// Value of the environment variable `name` of the service, or `None`.
///
/// The value is a secret and must not be logged.
#[must_use]
pub fn header_value(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// An agent with the roots of the system (ADR-0029).
#[allow(
    deprecated,
    reason = "ADR-0029: `ring` lacks post-quantum key exchange, but builds with `cc` alone"
)]
fn agent(timeout: Duration) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into()
}

fn attempt(agent: &ureq::Agent, request: &Request<'_>) -> Result<u16, String> {
    let mut post = agent.post(request.url);
    if let Some((name, value)) = &request.header {
        post = post.header(*name, value.as_str());
    }
    match post.send_json(request.body) {
        Ok(response) => {
            let status = response.status().as_u16();
            if status < 300 {
                Ok(status)
            } else {
                Err(format!("HTTP {status}"))
            }
        }
        Err(error) => Err(describe(&error)),
    }
}

/// A short description of a transport error.
///
/// Only errors that cannot echo the request are passed through. An invalid header is one of the
/// others.
fn describe(error: &ureq::Error) -> String {
    match error {
        ureq::Error::Io(io) => format!("connection failed: {io}"),
        ureq::Error::Timeout(_) => "timeout".to_owned(),
        ureq::Error::HostNotFound => "host not found".to_owned(),
        ureq::Error::ConnectionFailed => "connection failed".to_owned(),
        ureq::Error::Tls(reason) => format!("TLS error: {reason}"),
        ureq::Error::Rustls(tls) => format!("TLS error: {tls}"),
        ureq::Error::BadUri(_) => "invalid address".to_owned(),
        ureq::Error::Http(_) => "invalid request: check the address and the header".to_owned(),
        _ => "request failed".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::thread::{self, JoinHandle};

    use super::*;

    const SECRET: &str = "secret-value";

    /// Head and body of each request the test server saw.
    type Seen = JoinHandle<Vec<(String, Vec<u8>)>>;

    /// Answers one connection per status line.
    fn serve(statuses: &[&'static str]) -> (String, Seen) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/hook", listener.local_addr().unwrap());
        let statuses = statuses.to_vec();
        let server = thread::spawn(move || {
            statuses
                .into_iter()
                .map(|status| {
                    let (stream, _) = listener.accept().unwrap();
                    let mut reader = BufReader::new(stream);
                    let mut head = String::new();
                    while !head.ends_with("\r\n\r\n") {
                        assert!(reader.read_line(&mut head).unwrap() > 0);
                    }
                    let length = head
                        .lines()
                        .filter_map(|line| line.split_once(':'))
                        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                        .map_or(0, |(_, value)| value.trim().parse().unwrap());
                    let mut body = vec![0; length];
                    reader.read_exact(&mut body).unwrap();
                    let reply = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    reader.get_mut().write_all(reply.as_bytes()).unwrap();
                    (head, body)
                })
                .collect()
        });
        (url, server)
    }

    fn request<'a>(url: &'a str, body: &'a serde_json::Value) -> Request<'a> {
        Request {
            url,
            header: Some(("X-Token", SECRET.to_owned())),
            body,
            timeout: Duration::from_secs(10),
        }
    }

    fn run(request: &Request<'_>) -> (Result<u16, String>, Vec<Duration>) {
        let pauses = RefCell::new(Vec::new());
        let result = send(request, &|pause| {
            pauses.borrow_mut().push(pause);
            true
        });
        (result, pauses.into_inner())
    }

    #[test]
    fn posts_json_with_the_header() {
        let (url, server) = serve(&["204 No Content"]);
        let body = serde_json::json!({ "job": "a", "state": "done" });
        let (result, pauses) = run(&request(&url, &body));
        assert_eq!(result, Ok(204));
        assert!(pauses.is_empty());
        let seen = server.join().unwrap();
        let head = seen[0].0.to_ascii_lowercase();
        assert!(head.starts_with("post /hook http/1.1\r\n"));
        assert!(head.contains("\r\nx-token: secret-value\r\n"));
        assert!(head.contains("\r\ncontent-type: application/json"));
        let sent: serde_json::Value = serde_json::from_slice(&seen[0].1).unwrap();
        assert_eq!(sent, body);
    }

    #[test]
    fn retries_until_success() {
        let failed = "500 Internal Server Error";
        let (url, server) = serve(&[failed, failed, "200 OK"]);
        let body = serde_json::json!({});
        let (result, pauses) = run(&request(&url, &body));
        assert_eq!(result, Ok(200));
        assert_eq!(pauses, PAUSES);
        assert_eq!(server.join().unwrap().len(), 3);
    }

    #[test]
    fn fails_after_three_bad_statuses() {
        let failed = "500 Internal Server Error";
        let (url, server) = serve(&[failed, failed, failed]);
        let body = serde_json::json!({});
        let (result, pauses) = run(&request(&url, &body));
        let message = result.unwrap_err();
        assert!(message.contains("500"), "{message}");
        assert!(!message.contains(SECRET), "{message}");
        assert_eq!(pauses, PAUSES);
        assert_eq!(server.join().unwrap().len(), 3);
    }

    #[test]
    fn does_not_follow_redirects() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/hook", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            for _ in 0..3 {
                let (stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream);
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") {
                    assert!(reader.read_line(&mut head).unwrap() > 0);
                }
                // The body `{}` has two bytes.
                reader.read_exact(&mut [0; 2]).unwrap();
                reader
                    .get_mut()
                    .write_all(
                        b"HTTP/1.1 302 Found\r\nLocation: /other\r\n\
                          Content-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .unwrap();
            }
        });
        let body = serde_json::json!({});
        let (result, _) = run(&request(&url, &body));
        assert_eq!(result, Err("HTTP 302".to_owned()));
        server.join().unwrap();
    }

    #[test]
    fn reports_a_refused_connection_without_the_secret() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/hook", listener.local_addr().unwrap());
        drop(listener);
        let body = serde_json::json!({});
        let (result, pauses) = run(&request(&url, &body));
        let message = result.unwrap_err();
        assert!(!message.contains(SECRET), "{message}");
        assert_eq!(pauses, PAUSES);
    }

    #[test]
    fn keeps_the_secret_out_of_messages_and_debug_output() {
        let body = serde_json::json!({});
        let mut bad = request("http://127.0.0.1:9/hook", &body);
        bad.header = Some(("X-Token", format!("{SECRET}\n")));
        let message = run(&bad).0.unwrap_err();
        assert!(!message.contains(SECRET), "{message}");
        assert!(!format!("{bad:?}").contains(SECRET));
    }

    #[test]
    fn a_stop_during_a_pause_makes_no_further_attempt() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/hook", listener.local_addr().unwrap());
        drop(listener);
        let body = serde_json::json!({});
        let pauses = RefCell::new(0);
        let result = send(&request(&url, &body), &|_| {
            *pauses.borrow_mut() += 1;
            false
        });
        assert!(result.is_err());
        assert_eq!(*pauses.borrow(), 1);
    }

    #[test]
    fn unset_variable_has_no_value() {
        assert_eq!(header_value("SPORK_TEST_WEBHOOK_UNSET_7C1F"), None);
    }
}
