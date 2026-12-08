// SPDX-License-Identifier: GPL-3.0-or-later

//! Worker process protocol (ADR-0014, ADR-0019).
//!
//! Workers (PDFium render worker, the CLI as PDF worker) talk to their parent over
//! stdin/stdout in frames: a little-endian `u32` length followed by a postcard payload.
//! The worker's first frame is a [`Hello`] naming protocol and version; the parent refuses
//! workers that do not match. stderr is free for logs; nothing else may write to stdout.

use std::io::{self, BufReader, BufWriter, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub mod pdf;

/// Largest accepted frame payload (64 MiB). Protects against garbage on the pipe.
pub const MAX_FRAME_LEN: usize = 64 * 1024 * 1024;

/// First bytes of every [`Hello`].
pub const MAGIC: [u8; 4] = *b"SPRK";

/// Errors of the worker protocol.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Reading from or writing to the pipe failed.
    #[error("worker I/O: {0}")]
    Io(#[from] io::Error),
    /// A frame could not be encoded or decoded.
    #[error("worker frame: {0}")]
    Codec(#[from] postcard::Error),
    /// A frame is larger than [`MAX_FRAME_LEN`].
    #[error("worker frame of {0} bytes exceeds the limit")]
    FrameTooLarge(usize),
    /// The worker speaks another protocol or version.
    #[error("incompatible worker: expected {expected}, got {got}")]
    Incompatible {
        /// Protocol the parent expects, e.g. `pdf v1`.
        expected: String,
        /// What the worker announced.
        got: String,
    },
    /// The worker closed its output (crashed or exited).
    #[error("worker exited ({0})")]
    WorkerExited(String),
}

/// Result type of this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Name and version of a worker protocol. Bump the version on every incompatible change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Protocol {
    /// Short protocol name, e.g. `"pdf"` or `"render"`.
    pub name: &'static str,
    /// Protocol version.
    pub version: u32,
}

impl std::fmt::Display for Protocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} v{}", self.name, self.version)
    }
}

/// The worker's first frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    /// Always [`MAGIC`].
    pub magic: [u8; 4],
    /// Protocol name.
    pub protocol: String,
    /// Protocol version.
    pub version: u32,
    /// Program and version of the worker, for diagnostics.
    pub program: String,
}

impl Hello {
    /// The hello a worker sends for `protocol`.
    #[must_use]
    pub fn new(protocol: Protocol, program: &str) -> Self {
        Self {
            magic: MAGIC,
            protocol: protocol.name.to_owned(),
            version: protocol.version,
            program: program.to_owned(),
        }
    }

    /// Checks that this hello announces `protocol`.
    ///
    /// # Errors
    /// [`Error::Incompatible`] if magic, name or version differ.
    pub fn check(&self, protocol: Protocol) -> Result<()> {
        if self.magic == MAGIC && self.protocol == protocol.name && self.version == protocol.version
        {
            Ok(())
        } else {
            Err(Error::Incompatible {
                expected: protocol.to_string(),
                got: format!("{} v{} ({})", self.protocol, self.version, self.program),
            })
        }
    }
}

/// Writes one frame and flushes.
///
/// # Errors
/// On I/O or encoding errors, or if the message is too large.
pub fn write_frame<W: Write, T: Serialize>(writer: &mut W, message: &T) -> Result<()> {
    // The size first and then the message straight into the writer: a large request is not
    // held a second time as its frame.
    let size = postcard::experimental::serialized_size(message)?;
    if size > MAX_FRAME_LEN {
        return Err(Error::FrameTooLarge(size));
    }
    let len = u32::try_from(size).map_err(|_| Error::FrameTooLarge(size))?;
    let mut buffered = BufWriter::new(writer);
    buffered.write_all(&len.to_le_bytes())?;
    postcard::to_io(message, &mut buffered)?;
    buffered.flush()?;
    Ok(())
}

/// Reads one frame. Returns `None` if the stream ended cleanly before a new frame.
///
/// # Errors
/// On I/O or decoding errors, a truncated frame, or a frame above [`MAX_FRAME_LEN`].
pub fn read_frame<R: Read, T: DeserializeOwned>(reader: &mut R) -> Result<Option<T>> {
    let mut len = [0_u8; 4];
    let mut filled = 0;
    while filled < len.len() {
        match reader.read(&mut len[filled..])? {
            0 if filled == 0 => return Ok(None),
            0 => return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into()),
            n => filled += n,
        }
    }
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_FRAME_LEN {
        return Err(Error::FrameTooLarge(len));
    }
    let mut payload = vec![0_u8; len];
    reader.read_exact(&mut payload)?;
    Ok(Some(postcard::from_bytes(&payload)?))
}

/// A password sent to a worker. Its `Debug` output hides the value, so it never reaches a log.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Password(pub String);

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Password(***)")
    }
}

/// Sends frames before the final response of a request, e.g. progress, tells whether the
/// parent has asked to cancel, and can ask the parent before a step that cannot be undone.
pub struct Emitter<'a, Req, Resp> {
    output: &'a mut dyn Write,
    closed: &'a AtomicBool,
    incoming: &'a mpsc::Receiver<Result<Req>>,
    marker: std::marker::PhantomData<fn(&Resp)>,
}

impl<Req, Resp> std::fmt::Debug for Emitter<'_, Req, Resp> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Emitter").finish_non_exhaustive()
    }
}

impl<Req, Resp: Serialize> Emitter<'_, Req, Resp> {
    /// Sends one intermediate frame.
    ///
    /// # Errors
    /// On pipe or codec errors (usually: the parent has gone).
    pub fn emit(&mut self, message: &Resp) -> Result<()> {
        write_frame(&mut self.output, message)
    }

    /// Sends `message` and waits for the parent's answer: the next request frame, or `None`
    /// once the parent has closed stdin ([`Worker::cancel`]).
    ///
    /// For a step the parent must allow first, e.g. replacing files after the last progress
    /// frame. The parent sends no other request while one runs, so the next frame is the
    /// answer.
    ///
    /// # Errors
    /// On pipe or codec errors.
    pub fn ask(&mut self, message: &Resp) -> Result<Option<Req>> {
        write_frame(&mut self.output, message)?;
        match self.incoming.recv() {
            Ok(Ok(answer)) => Ok(Some(answer)),
            Ok(Err(Error::WorkerExited(_))) | Err(_) => Ok(None),
            Ok(Err(e)) => Err(e),
        }
    }

    /// The parent closed the worker's stdin ([`Worker::cancel`]): the running request should
    /// stop at the next safe point and answer.
    #[must_use]
    pub fn cancelled(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
}

/// What a worker's request handler wants to do next.
#[derive(Debug)]
pub enum Reply<T> {
    /// Send this response and wait for the next request.
    Continue(T),
    /// Send this response and end the worker.
    Stop(T),
}

/// Runs a worker on stdin/stdout: sends the hello, then answers requests until the parent
/// closes stdin or the handler returns [`Reply::Stop`].
///
/// # Errors
/// On pipe or codec errors.
pub fn serve<Req, Resp, F>(protocol: Protocol, program: &str, mut handle: F) -> Result<()>
where
    Req: DeserializeOwned + Send + 'static,
    Resp: Serialize,
    F: FnMut(Req) -> Reply<Resp>,
{
    serve_streaming(
        protocol,
        program,
        |request, _: &mut Emitter<'_, Req, Resp>| handle(request),
    )
}

/// Like [`serve`], but the handler may send intermediate frames (progress) through the
/// [`Emitter`] before its final response. The parent reads them with [`Worker::receive`].
///
/// Requests are read on a thread of their own. When the parent closes stdin
/// ([`Worker::cancel`]), [`Emitter::cancelled`] turns true: the running request can stop
/// cleanly and answer, then the worker ends. Ending the worker the hard way also works, but
/// leaves no chance to clean up. [`Emitter::ask`] waits for the parent's answer to a frame.
///
/// # Errors
/// On pipe or codec errors.
pub fn serve_streaming<Req, Resp, F>(protocol: Protocol, program: &str, mut handle: F) -> Result<()>
where
    Req: DeserializeOwned + Send + 'static,
    Resp: Serialize,
    F: FnMut(Req, &mut Emitter<'_, Req, Resp>) -> Reply<Resp>,
{
    let mut output = BufWriter::new(io::stdout().lock());
    write_frame(&mut output, &Hello::new(protocol, program))?;
    let closed = Arc::new(AtomicBool::new(false));
    let (requests, incoming) = mpsc::channel::<Result<Req>>();
    {
        let closed = Arc::clone(&closed);
        std::thread::spawn(move || {
            let mut input = BufReader::new(io::stdin());
            loop {
                let frame = read_frame::<_, Req>(&mut input);
                let end = !matches!(frame, Ok(Some(_)));
                if end {
                    closed.store(true, Ordering::Release);
                }
                let frame = frame
                    .and_then(|f| f.ok_or_else(|| Error::WorkerExited("stdin closed".to_owned())));
                if requests.send(frame).is_err() || end {
                    break;
                }
            }
        });
    }
    while let Ok(frame) = incoming.recv() {
        let request = match frame {
            Ok(request) => request,
            // End of input: the parent is done.
            Err(Error::WorkerExited(_)) => break,
            Err(e) => return Err(e),
        };
        let mut emitter = Emitter {
            output: &mut output,
            closed: &closed,
            incoming: &incoming,
            marker: std::marker::PhantomData,
        };
        match handle(request, &mut emitter) {
            Reply::Continue(response) => write_frame(&mut output, &response)?,
            Reply::Stop(response) => {
                write_frame(&mut output, &response)?;
                break;
            }
        }
    }
    Ok(())
}

/// A running worker process, seen from the parent. Killed when dropped.
#[derive(Debug)]
pub struct Worker {
    child: Child,
    input: Option<BufWriter<ChildStdin>>,
    output: BufReader<ChildStdout>,
    hello: Hello,
}

impl Worker {
    /// Starts `command` with piped stdin/stdout, inherits stderr, and checks its hello.
    ///
    /// # Errors
    /// If the process cannot start, exits before its hello, or speaks another protocol.
    pub fn spawn(mut command: Command, protocol: Protocol) -> Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let input = child.stdin.take().map(BufWriter::new);
        let output = child.stdout.take().map(BufReader::new);
        let (Some(input), Some(output)) = (input, output) else {
            let _ = child.kill();
            return Err(io::Error::other("worker pipes missing").into());
        };
        let mut worker = Self {
            child,
            input: Some(input),
            output,
            hello: Hello::new(protocol, ""),
        };
        let hello: Hello = worker.read_or_exit()?;
        hello.check(protocol)?;
        worker.hello = hello;
        Ok(worker)
    }

    /// The hello the worker sent.
    #[must_use]
    pub fn hello(&self) -> &Hello {
        &self.hello
    }

    /// Process id of the worker, e.g. to read its resource use.
    #[must_use]
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// Sends a request and waits for the response.
    ///
    /// # Errors
    /// If the worker exited or a frame is broken.
    pub fn request<Req: Serialize, Resp: DeserializeOwned>(
        &mut self,
        request: &Req,
    ) -> Result<Resp> {
        self.send(request)?;
        self.receive()
    }

    /// Sends a request without waiting; read the answer frames with [`receive`](Self::receive).
    ///
    /// # Errors
    /// If the worker exited.
    pub fn send<Req: Serialize>(&mut self, request: &Req) -> Result<()> {
        let Some(input) = self.input.as_mut() else {
            return Err(Error::WorkerExited("stdin already closed".to_owned()));
        };
        if let Err(e) = write_frame(input, request) {
            return Err(self.exit_reason().unwrap_or(e));
        }
        Ok(())
    }

    /// Waits for the next frame: an intermediate frame or the final response.
    ///
    /// # Errors
    /// If the worker exited or a frame is broken.
    pub fn receive<Resp: DeserializeOwned>(&mut self) -> Result<Resp> {
        self.read_or_exit()
    }

    /// Asks the worker to cancel its running request and then end: closes its stdin. Read
    /// the remaining frames with [`receive`](Self::receive) until the final response, then
    /// call [`shutdown`](Self::shutdown).
    pub fn cancel(&mut self) {
        self.input = None;
    }

    /// Closes the worker's stdin and waits for it to end.
    ///
    /// # Errors
    /// If waiting fails.
    pub fn shutdown(mut self) -> Result<ExitStatus> {
        self.input = None;
        Ok(self.child.wait()?)
    }

    fn read_or_exit<T: DeserializeOwned>(&mut self) -> Result<T> {
        match read_frame(&mut self.output) {
            Ok(Some(message)) => Ok(message),
            Ok(None) => Err(self
                .exit_reason()
                .unwrap_or_else(|| Error::WorkerExited("closed its output".to_owned()))),
            Err(e) => Err(self.exit_reason().unwrap_or(e)),
        }
    }

    /// If the process has ended, an error describing how.
    fn exit_reason(&mut self) -> Option<Error> {
        self.input = None;
        match self.child.wait() {
            Ok(status) => Some(Error::WorkerExited(status.to_string())),
            Err(e) => Some(e.into()),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.input = None;
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST: Protocol = Protocol {
        name: "test",
        version: 3,
    };

    #[test]
    fn passwords_stay_out_of_debug_output() {
        let secret = Password("geheim".to_owned());
        assert_eq!(format!("{secret:?}"), "Password(***)");
        let mut buf = Vec::new();
        write_frame(&mut buf, &Some(secret.clone())).unwrap();
        let back: Option<Password> = read_frame(&mut buf.as_slice()).unwrap().unwrap();
        assert_eq!(back, Some(secret));
    }

    #[test]
    fn frames_round_trip() {
        let mut buf = Vec::new();
        write_frame(&mut buf, &("tile", 7_u32, vec![1_u8, 2, 3])).unwrap();
        write_frame(&mut buf, &Hello::new(TEST, "spork 0.0.0")).unwrap();
        let mut reader = buf.as_slice();
        let first: (String, u32, Vec<u8>) = read_frame(&mut reader).unwrap().unwrap();
        assert_eq!(first, ("tile".to_owned(), 7, vec![1, 2, 3]));
        let hello: Hello = read_frame(&mut reader).unwrap().unwrap();
        hello.check(TEST).unwrap();
        assert!(read_frame::<_, Hello>(&mut reader).unwrap().is_none());
    }

    #[test]
    fn truncated_frame_is_an_error() {
        let mut buf = Vec::new();
        write_frame(&mut buf, &"hello").unwrap();
        buf.truncate(buf.len() - 1);
        assert!(read_frame::<_, String>(&mut buf.as_slice()).is_err());
        assert!(read_frame::<_, String>(&mut [1_u8, 0].as_slice()).is_err());
    }

    #[test]
    fn oversized_frame_is_rejected_before_allocation() {
        let len = u32::try_from(MAX_FRAME_LEN + 1).unwrap().to_le_bytes();
        let err = read_frame::<_, String>(&mut len.as_slice()).unwrap_err();
        assert!(matches!(err, Error::FrameTooLarge(_)));
    }

    #[test]
    fn hello_checks_protocol_and_version() {
        let hello = Hello::new(TEST, "x");
        assert!(
            hello
                .check(Protocol {
                    name: "test",
                    version: 4
                })
                .is_err()
        );
        assert!(
            hello
                .check(Protocol {
                    name: "pdf",
                    version: 3
                })
                .is_err()
        );
        let mut bad = hello.clone();
        bad.magic = *b"XXXX";
        assert!(bad.check(TEST).is_err());
    }
}
