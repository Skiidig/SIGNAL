//! Discord local IPC over Windows named pipes.
//!
//! - Pipe client uses `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION` so a
//!   local server cannot impersonate SIGNAL's token.
//! - The pipe server PID is resolved and must be a real Discord executable
//!   before the handshake is sent.
//! - Frames are bounded and every read/write is timed.
//! - No third-party Discord crate is required.
//!
//! # Overlapped I/O lifetime contract
//!
//! Every overlapped `ReadFile`/`WriteFile` is represented by one [`PendingOp`].
//! The operation owns, on the heap:
//!
//! * a boxed [`OVERLAPPED`] (a stable address the kernel can reference),
//! * the `Vec<u8>` submitted as the read/write buffer (write bytes are copied),
//! * a manual-reset event created for that operation only,
//! * the pipe `HANDLE` used to submit it.
//!
//! The kernel may reference those resources until the operation is
//! *terminal*. Terminal completion is established by observing the event and
//! then calling [`GetOverlappedResult`]. A caller deadline expiry calls
//! [`CancelIoEx`] with the exact `OVERLAPPED`, but cancellation is only a
//! request: completion is still established through the event. If that does
//! not happen within [`CANCEL_GRACE_MS`], ownership of the whole operation
//! (including the pipe handle) is transferred to a bounded completion reaper
//! thread which waits for the event before closing or freeing anything. The
//! connection is poisoned and never reused after any timed-out or cancelled
//! operation because Discord's byte stream may be desynchronized.

use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use signal_core::activity::Activity;
use signal_core::discord::framing::{
    encode_frame, FrameDecoder, MAX_FRAME_BYTES, OP_CLOSE, OP_PONG,
};
use signal_core::discord::mock::{TransportError, TransportErrorKind, TransportHealth};
use signal_core::discord::session::{RpcSession, SessionEvent};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_OPERATION_ABORTED,
    ERROR_PIPE_BUSY, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_FLAG_OVERLAPPED, FILE_SHARE_MODE, OPEN_EXISTING, SECURITY_IDENTIFICATION,
    SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Pipes::{GetNamedPipeServerProcessId, PeekNamedPipe, WaitNamedPipeW};
use windows::Win32::System::Threading::{CreateEventW, Sleep, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

const HANDSHAKE_TIMEOUT_MS: u64 = 4_000;
const ACTIVITY_TIMEOUT_MS: u64 = 2_500;
const READ_TIMEOUT_MS: u64 = 500;
const POLL_MS: u32 = 10;

/// How long the caller waits for `CancelIoEx` to reach terminal completion
/// before handing the operation to a reaper.
const CANCEL_GRACE_MS: u32 = 750;

/// At most this many completion reaper threads may exist at once. Reaper
/// threads only wait for already-cancelled operations and never call back
/// into a connection.
const REAPER_CAP: usize = 4;

/// A reaper re-issues cancellation and checks its event at this interval. It
/// never frees memory while the operation is unresolved.
const REAPER_WAIT_SLICE_MS: u32 = 30_000;

/// Size of one overlapped read. Frames larger than this are assembled by
/// [`FrameDecoder`], which enforces [`MAX_FRAME_BYTES`].
const READ_CHUNK_BYTES: usize = 8_192;

pub struct PipeConnection {
    /// Present only while no overlapped operation owns the handle.
    handle: Option<HANDLE>,
    session: RpcSession,
    decoder: FrameDecoder,
    /// Set for a protocol `OP_CLOSE` or a physical peer failure. The OS handle
    /// may still be open; `poll` must report `Closed` regardless.
    session_closed: bool,
}

impl PipeConnection {
    pub fn connect(app_id: &str, now_ms: i64) -> Result<Self, TransportError> {
        let candidates = (0..10u32).map(|index| format!(r"\\.\pipe\discord-ipc-{index}"));
        Self::connect_candidates(candidates, app_id, now_ms)
    }

    /// Scans candidate pipes in order. A candidate whose server is not Discord
    /// is closed and skipped; the scan only returns `Fatal` if a verified pipe
    /// yields an invalid session, never merely because a candidate was
    /// unrecognized.
    fn connect_candidates<I>(
        candidates: I,
        app_id: &str,
        now_ms: i64,
    ) -> Result<Self, TransportError>
    where
        I: IntoIterator<Item = String>,
    {
        let mut busy_seen = false;
        for path in candidates {
            match open_verified_pipe(&path) {
                Ok(Some(handle)) => {
                    let mut connection = Self::new(handle, app_id, now_ms)?;
                    connection.handshake(now_ms)?;
                    return Ok(connection);
                }
                Ok(None) => continue,
                Err(code) if code == ERROR_FILE_NOT_FOUND.0 => continue,
                Err(code) if code == ERROR_PIPE_BUSY.0 => {
                    busy_seen = true;
                    if wait_named_pipe(&path, 150) {
                        match open_verified_pipe(&path) {
                            Ok(Some(handle)) => {
                                let mut connection = Self::new(handle, app_id, now_ms)?;
                                connection.handshake(now_ms)?;
                                return Ok(connection);
                            }
                            Ok(None) | Err(_) => continue,
                        }
                    }
                }
                Err(_) => continue,
            }
        }
        Err(TransportError::new(
            TransportErrorKind::Unavailable,
            if busy_seen {
                "Discord IPC is busy"
            } else {
                "Discord is not running or local IPC is unavailable"
            },
        ))
    }

    /// Takes ownership of an already-open pipe handle. Closes the handle if the
    /// session cannot be constructed; nothing else owns it yet.
    fn new(handle: HANDLE, app_id: &str, now_ms: i64) -> Result<Self, TransportError> {
        let session = match RpcSession::new(app_id, now_ms) {
            Ok(session) => session,
            Err(_) => {
                // Safety: `handle` has not been submitted to any operation and
                // ownership is being returned here.
                unsafe {
                    let _ = CloseHandle(handle);
                }
                return Err(TransportError::new(
                    TransportErrorKind::Fatal,
                    "invalid Discord application ID",
                ));
            }
        };
        Ok(Self {
            handle: Some(handle),
            session,
            decoder: FrameDecoder::new(),
            session_closed: false,
        })
    }

    /// Test-only entry point that bypasses Discord process verification but
    /// uses the real pipe transport and handshake.
    #[cfg(test)]
    fn connect_test_pipe(path: &str, app_id: &str, now_ms: i64) -> Result<Self, TransportError> {
        let handle = open_pipe(path).map_err(|code| {
            TransportError::new(
                TransportErrorKind::Unavailable,
                format!("test pipe could not be opened ({code})"),
            )
        })?;
        let mut connection = Self::new(handle, app_id, now_ms)?;
        connection.handshake(now_ms)?;
        Ok(connection)
    }

    fn handshake(&mut self, _now_ms: i64) -> Result<(), TransportError> {
        let frame = self.session.handshake_frame().map_err(|_| {
            TransportError::new(TransportErrorKind::Fatal, "handshake could not be encoded")
        })?;
        let deadline = Instant::now() + Duration::from_millis(HANDSHAKE_TIMEOUT_MS);
        self.write_all_until(&frame, deadline)?;
        loop {
            for event in self.poll_events(deadline)? {
                match event {
                    SessionEvent::Ready => return Ok(()),
                    SessionEvent::RpcError { code, message } => {
                        return Err(map_rpc_error(code, &message));
                    }
                    SessionEvent::Closed { code, message } => {
                        return Err(map_close_error(code, &message));
                    }
                    _ => {}
                }
            }
            if Instant::now() >= deadline {
                return Err(TransportError::new(
                    TransportErrorKind::Timeout,
                    "Discord did not complete the handshake",
                ));
            }
            unsafe { Sleep(POLL_MS) };
        }
    }

    pub fn set_activity(
        &mut self,
        pid: u32,
        activity: Option<&Activity>,
        now_ms: i64,
    ) -> Result<(), TransportError> {
        if self.session_closed || self.handle.is_none() {
            return Err(TransportError::new(
                TransportErrorKind::Io,
                "Discord pipe is closed",
            ));
        }
        let (nonce, frame) = self
            .session
            .activity_frame(pid, activity, now_ms)
            .map_err(|_| {
                TransportError::new(TransportErrorKind::Protocol, "activity frame was rejected")
            })?;
        let deadline = Instant::now() + Duration::from_millis(ACTIVITY_TIMEOUT_MS);
        self.write_all_until(&frame, deadline)?;
        loop {
            for event in self.poll_events(deadline)? {
                match event {
                    SessionEvent::ActivityAcknowledged { nonce: ack } if ack == nonce => {
                        return Ok(())
                    }
                    SessionEvent::ActivityError { code, message, .. }
                    | SessionEvent::RpcError { code, message } => {
                        return Err(map_rpc_error(code, &message));
                    }
                    SessionEvent::Closed { code, message } => {
                        return Err(map_close_error(code, &message));
                    }
                    _ => {}
                }
            }
            if Instant::now() >= deadline {
                return Err(TransportError::new(
                    TransportErrorKind::Timeout,
                    "Discord did not acknowledge the activity",
                ));
            }
            unsafe { Sleep(POLL_MS) };
        }
    }

    /// Drains frames that are already available. The whole call shares one
    /// deadline, including any PONG reply written from inside the loop.
    fn poll_events(&mut self, deadline: Instant) -> Result<Vec<SessionEvent>, TransportError> {
        if self.session_closed {
            return Ok(Vec::new());
        }
        let Some(handle) = self.handle else {
            return Err(TransportError::new(
                TransportErrorKind::Io,
                "Discord pipe is closed",
            ));
        };
        let mut available = 0u32;
        let peek = unsafe { PeekNamedPipe(handle, None, 0, None, Some(&mut available), None) };
        if peek.is_err() {
            // The peer is gone. No operation is in flight here, so the handle
            // can be released immediately.
            self.session_closed = true;
            self.close_idle_handle();
            return Err(TransportError::new(
                TransportErrorKind::Io,
                "Discord pipe closed while reading",
            ));
        }
        if available == 0 {
            return Ok(Vec::new());
        }
        if Instant::now() >= deadline {
            return Ok(Vec::new());
        }
        let wanted = (available as usize)
            .min(READ_CHUNK_BYTES)
            .min(MAX_FRAME_BYTES);
        let Some(bytes) = self.read_chunk(wanted, deadline)? else {
            self.session_closed = true;
            self.close_idle_handle();
            return Err(TransportError::new(
                TransportErrorKind::Io,
                "Discord pipe closed while reading",
            ));
        };
        self.decoder.push(&bytes).map_err(|_| {
            TransportError::new(TransportErrorKind::Protocol, "invalid Discord frame")
        })?;
        let mut events = Vec::new();
        while let Ok(Some((opcode, payload))) = self.decoder.next_frame() {
            for event in self.session.handle_frame(opcode, &payload) {
                if let SessionEvent::Pong(reply) = &event {
                    let frame = encode_frame(OP_PONG, reply).map_err(|_| {
                        TransportError::new(TransportErrorKind::Protocol, "pong failed")
                    })?;
                    self.write_all_until(&frame, deadline)?;
                } else {
                    if matches!(event, SessionEvent::Closed { .. }) {
                        self.session_closed = true;
                    }
                    events.push(event);
                }
            }
        }
        Ok(events)
    }

    /// Bounded, non-blocking health probe: drains frames already available and
    /// reports a silently closed peer or protocol CLOSE instead of waiting for
    /// the next publish.
    pub fn poll(&mut self, _now_ms: i64) -> Result<TransportHealth, TransportError> {
        if self.session_closed || self.handle.is_none() {
            return Ok(TransportHealth::Closed);
        }
        let deadline = Instant::now() + Duration::from_millis(READ_TIMEOUT_MS);
        match self.poll_events(deadline) {
            Ok(_) => {
                if self.session_closed {
                    Ok(TransportHealth::Closed)
                } else {
                    Ok(TransportHealth::Alive)
                }
            }
            Err(error) if error.kind == TransportErrorKind::Io => Ok(TransportHealth::Closed),
            Err(error) => Err(error),
        }
    }

    pub fn shutdown(&mut self) {
        if self.handle.is_none() {
            // A timed-out or cancelled operation already consumed the handle
            // (and closed it itself or transferred it to a reaper). Nothing
            // here may touch kernel-referenced memory.
            self.session_closed = true;
            return;
        }
        if self.session_closed {
            self.close_idle_handle();
            return;
        }
        let close = encode_frame(OP_CLOSE, &serde_json::json!({}));
        if let Ok(frame) = close {
            let deadline = Instant::now() + Duration::from_millis(READ_TIMEOUT_MS);
            // A failed close frame always poisons the connection; the helper
            // closes or reaps the handle before returning.
            let _ = self.write_all_until(&frame, deadline);
        }
        self.session_closed = true;
        self.close_idle_handle();
    }

    fn close_idle_handle(&mut self) {
        if let Some(handle) = self.handle.take() {
            // Safety: every caller only reaches this point when no overlapped
            // operation owns the handle (the field is taken on submission).
            unsafe {
                let _ = CloseHandle(handle);
            }
        }
    }

    fn write_all_until(&mut self, bytes: &[u8], deadline: Instant) -> Result<(), TransportError> {
        let mut offset = 0usize;
        while offset < bytes.len() {
            if Instant::now() >= deadline {
                // Nothing was submitted for this iteration; the stream is
                // still consistent and the caller decides what to do.
                return Err(TransportError::new(
                    TransportErrorKind::Timeout,
                    "Discord pipe write timed out",
                ));
            }
            let Some(handle) = self.handle else {
                return Err(TransportError::new(
                    TransportErrorKind::Io,
                    "Discord pipe is closed",
                ));
            };
            // Create the operation event before taking the handle so a failed
            // event allocation leaves ownership with the connection.
            let event = create_manual_event()?;
            let mut op = PendingOp::write(handle, event, &bytes[offset..]);
            self.handle = None;
            if matches!(op.submit(), SubmitResult::Failed) {
                op.release(false);
                self.session_closed = true;
                return Err(TransportError::new(
                    TransportErrorKind::Io,
                    "Discord pipe write failed",
                ));
            }
            let outcome = op.wait_for_terminal(deadline);
            match outcome.completion {
                Completion::Success(transferred) if !outcome.timed_out => {
                    let handle = op
                        .release(true)
                        .expect("a successful operation returns its handle");
                    self.handle = Some(handle);
                    if transferred == 0 {
                        self.session_closed = true;
                        self.close_idle_handle();
                        return Err(TransportError::new(
                            TransportErrorKind::Io,
                            "Discord pipe write failed",
                        ));
                    }
                    offset += (transferred as usize).min(bytes.len() - offset);
                }
                Completion::Unresolved => {
                    // Ownership of the operation, its event and the pipe
                    // handle moves to the reaper. Nothing is freed here.
                    self.session_closed = true;
                    transfer_to_reaper(op);
                    return Err(TransportError::new(
                        TransportErrorKind::Timeout,
                        "Discord pipe write timed out",
                    ));
                }
                Completion::Success(_) => {
                    // The operation won the cancellation race after the
                    // deadline. Its result is discarded and the stream is
                    // treated as desynchronized.
                    op.release(false);
                    self.session_closed = true;
                    return Err(TransportError::new(
                        TransportErrorKind::Timeout,
                        "Discord pipe write timed out",
                    ));
                }
                Completion::Cancelled | Completion::Failed => {
                    op.release(false);
                    self.session_closed = true;
                    return Err(if outcome.timed_out {
                        TransportError::new(
                            TransportErrorKind::Timeout,
                            "Discord pipe write timed out",
                        )
                    } else {
                        TransportError::new(TransportErrorKind::Io, "Discord pipe write failed")
                    });
                }
            }
        }
        Ok(())
    }

    fn read_chunk(
        &mut self,
        len: usize,
        deadline: Instant,
    ) -> Result<Option<Vec<u8>>, TransportError> {
        let Some(handle) = self.handle else {
            return Err(TransportError::new(
                TransportErrorKind::Io,
                "Discord pipe is closed",
            ));
        };
        // Create the operation event before taking the handle so a failed
        // event allocation leaves ownership with the connection.
        let event = create_manual_event()?;
        let mut op = PendingOp::read(handle, event, len);
        self.handle = None;
        if matches!(op.submit(), SubmitResult::Failed) {
            op.release(false);
            self.session_closed = true;
            return Err(TransportError::new(
                TransportErrorKind::Io,
                "Discord pipe read failed",
            ));
        }
        let outcome = op.wait_for_terminal(deadline);
        match outcome.completion {
            Completion::Success(transferred) if !outcome.timed_out => {
                let handle = op
                    .release(true)
                    .expect("a successful operation returns its handle");
                self.handle = Some(handle);
                if transferred == 0 {
                    // A successful zero-byte read on a byte pipe is EOF.
                    Ok(None)
                } else {
                    Ok(Some(op.buffer_bytes(transferred)))
                }
            }
            Completion::Unresolved => {
                self.session_closed = true;
                transfer_to_reaper(op);
                Err(TransportError::new(
                    TransportErrorKind::Timeout,
                    "Discord pipe read timed out",
                ))
            }
            Completion::Success(_) => {
                op.release(false);
                self.session_closed = true;
                Err(TransportError::new(
                    TransportErrorKind::Timeout,
                    "Discord pipe read timed out",
                ))
            }
            Completion::Cancelled | Completion::Failed => {
                op.release(false);
                self.session_closed = true;
                Err(if outcome.timed_out {
                    TransportError::new(TransportErrorKind::Timeout, "Discord pipe read timed out")
                } else {
                    TransportError::new(TransportErrorKind::Io, "Discord pipe read failed")
                })
            }
        }
    }

    /// Test-only: submit a read without the `PeekNamedPipe` guard so a test can
    /// exercise a genuinely pending read. The caller owns the returned
    /// operation and must settle or reap it.
    #[cfg(test)]
    fn start_pending_read_for_test(&mut self, len: usize) -> PendingOp {
        let handle = self.handle.take().expect("test connection is open");
        let event = create_manual_event().expect("test event");
        let mut op = PendingOp::read(handle, event, len);
        assert!(matches!(op.submit(), SubmitResult::Pending));
        op
    }

    /// Test-only: write raw bytes with an explicit deadline.
    #[cfg(test)]
    fn write_for_test(&mut self, bytes: &[u8], timeout: Duration) -> Result<(), TransportError> {
        let deadline = Instant::now() + timeout;
        self.write_all_until(bytes, deadline)
    }

    /// Test-only: submit and wait for a raw read with an explicit deadline.
    #[cfg(test)]
    fn read_for_test(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, TransportError> {
        let deadline = Instant::now() + timeout;
        self.read_chunk(READ_CHUNK_BYTES, deadline)
    }
}

impl Drop for PipeConnection {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Terminal state of a submitted overlapped operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpState {
    /// Prepared or submitted; the kernel may own the operation.
    Pending,
    /// `CancelIoEx` has been requested for this exact `OVERLAPPED`.
    CancellationRequested,
    /// `GetOverlappedResult` reported success.
    CompletedSuccess,
    /// `GetOverlappedResult` reported a terminal error.
    CompletedError,
    /// `GetOverlappedResult` reported `ERROR_OPERATION_ABORTED`.
    TerminalCancelled,
    /// Cancellation was requested but terminal completion was not observed in
    /// the caller's grace period. Ownership must move to a reaper.
    Unresolved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpKind {
    Read,
    Write,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SubmitResult {
    Immediate,
    Pending,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Completion {
    Success(u32),
    Failed,
    Cancelled,
    Unresolved,
}

struct WaitOutcome {
    completion: Completion,
    timed_out: bool,
}

/// A single overlapped named-pipe operation. See the module-level lifetime
/// contract: the `OVERLAPPED` is boxed, the buffer is owned, the event is
/// per-operation and the pipe handle is moved into the operation while it is
/// in flight.
struct PendingOp {
    handle: HANDLE,
    event: HANDLE,
    overlapped: Option<Box<OVERLAPPED>>,
    buffer: Option<Vec<u8>>,
    kind: OpKind,
    state: OpState,
    released: bool,
}

// Safety: Win32 handles are process-wide and are not thread-affine; Wait,
// CancelIoEx, GetOverlappedResult and CloseHandle may be called from any
// thread. A `PendingOp` has unique ownership and is never touched by two
// threads at once (the caller either keeps it or moves it to one reaper).
unsafe impl Send for PendingOp {}

impl PendingOp {
    fn write(handle: HANDLE, event: HANDLE, bytes: &[u8]) -> Self {
        Self::new(handle, event, OpKind::Write, bytes.to_vec())
    }

    fn read(handle: HANDLE, event: HANDLE, len: usize) -> Self {
        Self::new(handle, event, OpKind::Read, vec![0u8; len])
    }

    fn new(handle: HANDLE, event: HANDLE, kind: OpKind, buffer: Vec<u8>) -> Self {
        let mut overlapped = Box::new(OVERLAPPED::default());
        overlapped.hEvent = event;
        Self {
            handle,
            event,
            overlapped: Some(overlapped),
            buffer: Some(buffer),
            kind,
            state: OpState::Pending,
            released: false,
        }
    }

    fn overlapped_ref(&self) -> &OVERLAPPED {
        self.overlapped
            .as_deref()
            .expect("overlapped storage exists until terminal release")
    }

    /// Submits exactly once. On success the kernel owns the boxed
    /// `OVERLAPPED`, the event and the buffer until completion is terminal.
    fn submit(&mut self) -> SubmitResult {
        let overlapped = self
            .overlapped
            .as_deref_mut()
            .expect("overlapped storage exists before submission");
        let buffer = self
            .buffer
            .as_mut()
            .expect("buffer exists before submission");
        let result = match self.kind {
            OpKind::Write => unsafe {
                WriteFile(self.handle, Some(&buffer[..]), None, Some(overlapped))
            },
            OpKind::Read => unsafe {
                ReadFile(self.handle, Some(&mut buffer[..]), None, Some(overlapped))
            },
        };
        match result {
            Ok(()) => {
                self.state = OpState::CompletedSuccess;
                SubmitResult::Immediate
            }
            Err(error) if is_win32_error(&error, ERROR_IO_PENDING.0) => {
                self.state = OpState::Pending;
                SubmitResult::Pending
            }
            Err(_) => {
                self.state = OpState::CompletedError;
                SubmitResult::Failed
            }
        }
    }

    /// Waits for terminal completion or the caller deadline. A zero remaining
    /// deadline is treated exactly like an expired one: a pending operation is
    /// cancelled, never abandoned.
    fn wait_for_terminal(&mut self, deadline: Instant) -> WaitOutcome {
        self.wait_for_terminal_with_grace(deadline, Duration::from_millis(CANCEL_GRACE_MS.into()))
    }

    fn wait_for_terminal_with_grace(&mut self, deadline: Instant, grace: Duration) -> WaitOutcome {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let millis = remaining.as_millis().min(u32::MAX as u128) as u32;
        // A zero timeout would mean INFINITE to WaitForSingleObject, so it is
        // never passed through.
        if millis > 0 {
            let wait = unsafe { WaitForSingleObject(self.event, millis) };
            if wait.0 == WAIT_OBJECT_0.0 {
                return WaitOutcome {
                    completion: self.query_completion(),
                    timed_out: false,
                };
            }
        }
        WaitOutcome {
            completion: self.cancel_and_settle(grace),
            timed_out: true,
        }
    }

    /// Requests cancellation of this exact operation and waits a bounded grace
    /// for terminal completion. `ERROR_NOT_FOUND` is an expected race (the
    /// operation may have completed); the event remains the authority.
    fn cancel_and_settle(&mut self, grace: Duration) -> Completion {
        self.state = OpState::CancellationRequested;
        // Safety: the operation is still ours and its boxed OVERLAPPED address
        // has not changed; the handle stays open until completion is known.
        unsafe {
            let _ = CancelIoEx(
                self.handle,
                Some(self.overlapped_ref() as *const OVERLAPPED),
            );
        }
        let grace_ms = grace.as_millis().min(u32::MAX as u128) as u32;
        let wait = unsafe { WaitForSingleObject(self.event, grace_ms) };
        if wait.0 == WAIT_OBJECT_0.0 {
            return self.query_completion();
        }
        // The caller must not free anything now. Mark the operation unresolved
        // so Drop refuses to release kernel-referenced memory if a reaper
        // cannot be started.
        self.state = OpState::Unresolved;
        Completion::Unresolved
    }

    /// Establishes the terminal result. Must only be called after the event is
    /// signaled (or for a submission that completed synchronously).
    fn query_completion(&mut self) -> Completion {
        let mut transferred = 0u32;
        // Safety: the operation belongs to this op and its OVERLAPPED is alive
        // until release. `bWait = false` because completion is already known.
        let result = unsafe {
            GetOverlappedResult(self.handle, self.overlapped_ref(), &mut transferred, false)
        };
        match result {
            Ok(()) => {
                self.state = OpState::CompletedSuccess;
                Completion::Success(transferred)
            }
            Err(error) if is_win32_error(&error, ERROR_OPERATION_ABORTED.0) => {
                self.state = OpState::TerminalCancelled;
                Completion::Cancelled
            }
            Err(_) => {
                self.state = OpState::CompletedError;
                Completion::Failed
            }
        }
    }

    /// Releases kernel-referenced resources only after terminal completion.
    /// Returns the pipe handle only for a successful operation that the caller
    /// may reuse; every other path closes it.
    fn release(&mut self, keep_handle: bool) -> Option<HANDLE> {
        if self.released {
            return None;
        }
        debug_assert!(
            self.is_terminal(),
            "an operation must be terminal before its resources are released"
        );
        let keep = keep_handle && self.state == OpState::CompletedSuccess;
        let mut kept = None;
        // Safety: the event is only closed after terminal completion was
        // established through it (or the submission failed immediately).
        unsafe {
            if !self.event.is_invalid() {
                let _ = CloseHandle(self.event);
            }
            self.event = HANDLE::default();
            if keep {
                kept = Some(self.handle);
            } else if !self.handle.is_invalid() {
                let _ = CloseHandle(self.handle);
            }
            self.handle = HANDLE::default();
        }
        self.released = true;
        kept
    }

    fn buffer_bytes(&self, transferred: u32) -> Vec<u8> {
        let Some(buffer) = self.buffer.as_ref() else {
            return Vec::new();
        };
        let len = (transferred as usize).min(buffer.len());
        buffer[..len].to_vec()
    }

    fn is_terminal(&self) -> bool {
        matches!(
            self.state,
            OpState::CompletedSuccess | OpState::CompletedError | OpState::TerminalCancelled
        )
    }

    /// Reaper entry point. Waits without freeing anything until the kernel
    /// signals completion, then queries the terminal result and releases the
    /// event and handle.
    fn reap(mut self) {
        loop {
            let wait = unsafe { WaitForSingleObject(self.event, REAPER_WAIT_SLICE_MS) };
            if wait.0 == WAIT_OBJECT_0.0 {
                break;
            }
            // The operation is still unresolved. Re-request cancellation with
            // the exact OVERLAPPED and keep the memory alive.
            unsafe {
                let _ = CancelIoEx(
                    self.handle,
                    Some(self.overlapped_ref() as *const OVERLAPPED),
                );
            }
            if wait.0 != WAIT_TIMEOUT.0 {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        let _ = self.query_completion();
        let _ = self.release(false);
    }

    #[cfg(test)]
    fn request_cancel_for_test(&mut self) {
        self.state = OpState::CancellationRequested;
        unsafe {
            let _ = CancelIoEx(
                self.handle,
                Some(self.overlapped_ref() as *const OVERLAPPED),
            );
        }
    }

    #[cfg(test)]
    fn state_for_test(&self) -> OpState {
        self.state
    }
}

impl Drop for PendingOp {
    fn drop(&mut self) {
        if self.released {
            return;
        }
        if self.is_terminal() {
            let _ = self.release(false);
            return;
        }
        // Pending, cancellation-requested or unresolved without a reaper.
        // Freeing the OVERLAPPED or buffer now could be a use-after-free in
        // the kernel. Leaking is the only memory-safe option; normal paths
        // always settle or transfer the operation first.
        if let Some(overlapped) = self.overlapped.take() {
            std::mem::forget(overlapped);
        }
        if let Some(buffer) = self.buffer.take() {
            std::mem::forget(buffer);
        }
    }
}

struct ReaperSlot {
    thread: JoinHandle<()>,
}

#[derive(Default)]
struct ReaperRegistry {
    next_id: u64,
    slots: Vec<ReaperSlot>,
}

fn reaper_registry() -> &'static Mutex<ReaperRegistry> {
    static REGISTRY: OnceLock<Mutex<ReaperRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(ReaperRegistry::default()))
}

fn with_registry<R>(run: impl FnOnce(&mut ReaperRegistry) -> R) -> R {
    let mut registry = reaper_registry()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    run(&mut registry)
}

/// Joins and removes threads that have already finished. Joining a finished
/// thread returns immediately and releases its thread handle.
fn prune_finished(registry: &mut ReaperRegistry) {
    let mut index = 0;
    while index < registry.slots.len() {
        if registry.slots[index].thread.is_finished() {
            let slot = registry.slots.remove(index);
            let _ = slot.thread.join();
        } else {
            index += 1;
        }
    }
}

/// Transfers an unresolved operation (and therefore its event, buffer and pipe
/// handle) to a bounded reaper. If the cap is reached the oldest reaper is
/// joined first.
///
/// Joining is safe because a reaper only waits for an operation whose
/// cancellation was already requested; it never calls back into the connection,
/// never takes the registry lock and cannot deadlock against this path. The
/// hard cap keeps thread and memory growth bounded even if the kernel is
/// pathologically slow to complete a cancellation.
fn transfer_to_reaper(op: PendingOp) {
    // The whole check/spawn/push sequence holds the registry lock so concurrent
    // transfers cannot exceed REAPER_CAP between the check and the insertion.
    // Reaper threads never take this lock, so spawning and joining here cannot
    // deadlock.
    with_registry(|registry| {
        prune_finished(registry);
        if registry.slots.len() >= REAPER_CAP {
            let oldest = registry.slots.remove(0);
            let _ = oldest.thread.join();
        }
        let id = registry.next_id;
        registry.next_id = registry.next_id.wrapping_add(1);
        let spawned = std::thread::Builder::new()
            .name(format!("signal-pipe-reaper-{id}"))
            .spawn(move || op.reap());
        match spawned {
            Ok(thread) => registry.slots.push(ReaperSlot { thread }),
            Err(_) => {
                // The closure was dropped with the spawn attempt.
                // `PendingOp::drop` deliberately leaks unresolved
                // kernel-referenced memory rather than freeing it unsafely; a
                // thread could not be created, which is a resource-exhaustion
                // path, not a normal one.
            }
        }
    });
}

#[cfg(test)]
fn active_reapers() -> usize {
    with_registry(|registry| {
        prune_finished(registry);
        registry.slots.len()
    })
}

#[cfg(test)]
fn wait_for_reapers(timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if active_reapers() == 0 {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn create_manual_event() -> Result<HANDLE, TransportError> {
    // Safety: no security attributes, unnamed manual-reset event.
    unsafe { CreateEventW(None, true, false, PCWSTR::null()) }
        .map_err(|_| TransportError::new(TransportErrorKind::Io, "pipe event could not be created"))
}

/// True when a `windows` error carries the given Win32 status code. Win32
/// failures surface as HRESULT 0x8007xxxx, so the low 16 bits are the code.
fn is_win32_error(error: &windows::core::Error, code: u32) -> bool {
    (error.code().0 as u32 & 0xFFFF) == (code & 0xFFFF)
}

#[cfg(test)]
thread_local! {
    pub(crate) static SPY_PIPE_OPENS: std::cell::Cell<Option<usize>> = const {
        std::cell::Cell::new(None)
    };
}

fn open_pipe(path: &str) -> Result<HANDLE, u32> {
    #[cfg(test)]
    if SPY_PIPE_OPENS.with(|attempts| {
        if let Some(count) = attempts.get() {
            attempts.set(Some(count + 1));
            true
        } else {
            false
        }
    }) {
        // Intercept at the actual CreateFile boundary. A regression in mock
        // routing is countable without touching any Windows pipe.
        return Err(ERROR_FILE_NOT_FOUND.0);
    }
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let flags = FILE_FLAGS_AND_ATTRIBUTES(
        FILE_ATTRIBUTE_NORMAL.0
            | SECURITY_SQOS_PRESENT.0
            | SECURITY_IDENTIFICATION.0
            | FILE_FLAG_OVERLAPPED.0,
    );
    let result = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_MODE(0),
            None,
            OPEN_EXISTING,
            flags,
            None,
        )
    };
    match result {
        Ok(handle) => Ok(handle),
        Err(_) => Err(unsafe { GetLastError().0 }),
    }
}

/// Opens a candidate pipe and verifies its server is a Discord executable.
/// Returns `Ok(None)` after closing the handle when the server is unrecognized;
/// `Err(code)` carries the Win32 open error so the caller can apply busy/retry
/// handling.
fn open_verified_pipe(path: &str) -> Result<Option<HANDLE>, u32> {
    let handle = open_pipe(path)?;
    if verify_discord_server(handle) {
        Ok(Some(handle))
    } else {
        // Safety: `handle` has not been submitted to any operation and the
        // unrecognized pipe is closed before scanning the next candidate.
        unsafe {
            let _ = CloseHandle(handle);
        }
        Ok(None)
    }
}

fn wait_named_pipe(path: &str, timeout_ms: u32) -> bool {
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe { WaitNamedPipeW(PCWSTR(wide.as_ptr()), timeout_ms).as_bool() }
}

fn verify_discord_server(handle: HANDLE) -> bool {
    let mut pid = 0u32;
    if unsafe { GetNamedPipeServerProcessId(handle, &mut pid) }.is_err() || pid == 0 {
        return false;
    }
    let Some(path) = super::process::image_path_for_pid(pid) else {
        return false;
    };
    is_discord_image_path(&path)
}

/// Basename-only check for the pipe server image path resolved by
/// `verify_discord_server` (`GetNamedPipeServerProcessId` +
/// `image_path_for_pid`). Only official Discord client executable names
/// are accepted, in any install layout (Squirrel `app-*`, Phoenix
/// `phoenix-*`, or unversioned/custom directories); helper processes
/// such as `DiscordSystemHelper.exe` are not the IPC server and are
/// rejected. Authenticode is intentionally not invoked in the hot
/// path; this is an additional local check, not a substitute for OS
/// access controls.
fn is_discord_image_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let file = lower.rsplit(['\\', '/']).next().unwrap_or("");
    matches!(
        file,
        "discord.exe" | "discordptb.exe" | "discordcanary.exe" | "discorddevelopment.exe"
    )
}

fn map_close_error(code: Option<i64>, message: &str) -> TransportError {
    match code {
        Some(4000) | Some(4004) | Some(4005) => TransportError::new(
            TransportErrorKind::Fatal,
            format!(
                "Discord rejected the connection ({}){}",
                code.unwrap_or(0),
                if message.is_empty() { "" } else { ": " }
            ) + message,
        ),
        Some(4002) => TransportError::new(
            TransportErrorKind::RateLimited,
            "Discord is rate limiting connections",
        ),
        _ => TransportError::new(
            TransportErrorKind::Protocol,
            "Discord closed the connection",
        ),
    }
}

fn map_rpc_error(code: Option<i64>, _message: &str) -> TransportError {
    match code {
        Some(4000) | Some(4004) | Some(4005) => TransportError::new(
            TransportErrorKind::Fatal,
            format!("Discord rejected the activity ({})", code.unwrap_or(0)),
        ),
        Some(5011) | Some(4002) => TransportError::new(
            TransportErrorKind::RateLimited,
            "Discord rate limit reached; retrying shortly",
        ),
        _ => TransportError::new(
            TransportErrorKind::Rejected,
            "Discord rejected the activity",
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex, RwLock};
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use serde_json::json;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_BROKEN_PIPE, ERROR_NOT_FOUND, ERROR_NO_DATA,
        ERROR_PIPE_CONNECTED, ERROR_PIPE_NOT_CONNECTED, HANDLE,
    };
    use windows::Win32::Storage::FileSystem::{
        FlushFileBuffers, ReadFile, WriteFile, PIPE_ACCESS_DUPLEX,
    };
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PeekNamedPipe, PIPE_READMODE_BYTE,
        PIPE_TYPE_BYTE, PIPE_WAIT,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};

    use super::*;

    const APP_ID: &str = "123456789012345678";
    const SERVER_TIMEOUT: Duration = Duration::from_secs(5);

    /// Serializes process-wide handle-count assertions against concurrent pipe
    /// tests while allowing normal pipe tests to run in parallel.
    static PIPE_TEST_LOCK: RwLock<()> = RwLock::new(());

    // -- Fixture -----------------------------------------------------------

    /// Sends a Win32 HANDLE to the server thread. Handles are process-wide and
    /// the server thread has exclusive use of this one.
    #[derive(Clone, Copy)]
    struct SendHandle(HANDLE);

    unsafe impl Send for SendHandle {}

    impl SendHandle {
        fn get(self) -> HANDLE {
            self.0
        }
    }

    struct TestServer {
        path: String,
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    impl TestServer {
        fn start<F>(tag: &str, buffer_bytes: u32, script: F) -> Self
        where
            F: FnOnce(HANDLE, Arc<AtomicBool>) + Send + 'static,
        {
            let path = unique_pipe_name(tag);
            let wide_path = wide(&path);
            let handle = unsafe {
                CreateNamedPipeW(
                    PCWSTR(wide_path.as_ptr()),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    1,
                    buffer_bytes,
                    buffer_bytes,
                    0,
                    None,
                )
            };
            assert!(
                !handle.is_invalid(),
                "CreateNamedPipeW failed: {:?}",
                unsafe { GetLastError() }
            );
            let stop = Arc::new(AtomicBool::new(false));
            let thread_stop = Arc::clone(&stop);
            let thread_handle = SendHandle(handle);
            let thread = thread::Builder::new()
                .name(format!("signal-pipe-test-{tag}"))
                .spawn(move || {
                    let handle = thread_handle.get();
                    // The client's CreateFileW completes the server side.
                    if let Err(error) = unsafe { ConnectNamedPipe(handle, None) } {
                        if !is_win32_error(&error, ERROR_PIPE_CONNECTED.0)
                            && !is_win32_error(&error, ERROR_NO_DATA.0)
                        {
                            unsafe {
                                let _ = CloseHandle(handle);
                            }
                            return;
                        }
                    }
                    script(handle, thread_stop);
                    unsafe {
                        let _ = FlushFileBuffers(handle);
                        let _ = DisconnectNamedPipe(handle);
                        let _ = CloseHandle(handle);
                    }
                })
                .expect("spawn pipe test server");
            Self {
                path,
                stop,
                thread: Some(thread),
            }
        }

        fn join(mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    impl Drop for TestServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    fn unique_pipe_name(tag: &str) -> String {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        format!(
            r"\\.\pipe\signal-test-{tag}-{}-{nanos:x}-{sequence}",
            std::process::id()
        )
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn process_handle_count() -> u32 {
        let mut count = 0u32;
        unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) }
            .expect("GetProcessHandleCount");
        count
    }

    fn server_wait_readable(handle: HANDLE, stop: &AtomicBool, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if stop.load(Ordering::SeqCst) {
                return false;
            }
            let mut available = 0u32;
            if unsafe { PeekNamedPipe(handle, None, 0, None, Some(&mut available), None) }.is_err()
            {
                return false;
            }
            if available > 0 {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            thread::sleep((deadline - now).min(Duration::from_millis(2)));
        }
    }

    fn server_read_exact(handle: HANDLE, stop: &AtomicBool, length: usize) -> Option<Vec<u8>> {
        let mut bytes = Vec::with_capacity(length);
        while bytes.len() < length {
            if !server_wait_readable(handle, stop, SERVER_TIMEOUT) {
                return None;
            }
            let want = length - bytes.len();
            let mut chunk = vec![0u8; want];
            let mut read = 0u32;
            let result = unsafe { ReadFile(handle, Some(&mut chunk), Some(&mut read), None) };
            if result.is_err() || read == 0 {
                return None;
            }
            bytes.extend_from_slice(&chunk[..read as usize]);
        }
        Some(bytes)
    }

    fn server_read_frame(handle: HANDLE, stop: &AtomicBool) -> Option<(u32, serde_json::Value)> {
        let header = server_read_exact(handle, stop, 8)?;
        let opcode = u32::from_le_bytes(header[0..4].try_into().ok()?);
        let length = u32::from_le_bytes(header[4..8].try_into().ok()?) as usize;
        if length > MAX_FRAME_BYTES {
            return None;
        }
        let body = server_read_exact(handle, stop, length)?;
        let value = serde_json::from_slice(&body).ok()?;
        Some((opcode, value))
    }

    fn server_write_raw(handle: HANDLE, bytes: &[u8]) -> bool {
        let mut offset = 0usize;
        while offset < bytes.len() {
            let mut written = 0u32;
            let result =
                unsafe { WriteFile(handle, Some(&bytes[offset..]), Some(&mut written), None) };
            if result.is_err() || written == 0 {
                return false;
            }
            offset += written as usize;
        }
        true
    }

    fn server_write_frame(handle: HANDLE, opcode: u32, payload: &serde_json::Value) -> bool {
        match encode_frame(opcode, payload) {
            Ok(frame) => server_write_raw(handle, &frame),
            Err(_) => false,
        }
    }

    fn server_complete_handshake(handle: HANDLE, stop: &AtomicBool) -> bool {
        let Some((opcode, _)) = server_read_frame(handle, stop) else {
            return false;
        };
        opcode == signal_core::discord::framing::OP_HANDSHAKE
            && server_write_frame(
                handle,
                signal_core::discord::framing::OP_FRAME,
                &json!({"cmd":"DISPATCH","evt":"READY","data":{"v":1}}),
            )
    }

    fn server_read_activity_nonce(handle: HANDLE, stop: &AtomicBool) -> Option<String> {
        let (opcode, payload) = server_read_frame(handle, stop)?;
        if opcode != signal_core::discord::framing::OP_FRAME {
            return None;
        }
        payload.get("nonce")?.as_str().map(str::to_owned)
    }

    fn server_ack(handle: HANDLE, nonce: &str) -> bool {
        server_write_frame(
            handle,
            signal_core::discord::framing::OP_FRAME,
            &json!({"cmd":"SET_ACTIVITY","nonce":nonce,"data":null}),
        )
    }

    fn server_wait_for_client_close(handle: HANDLE, stop: &AtomicBool) {
        let _ = server_read_frame(handle, stop);
    }

    fn server_wait_for_peer_eof(handle: HANDLE, stop: &AtomicBool, _timeout: Duration) -> bool {
        if stop.load(Ordering::SeqCst) {
            return false;
        }
        let mut buf = [0u8; 1];
        let mut read = 0u32;
        match unsafe { ReadFile(handle, Some(&mut buf), Some(&mut read), None) } {
            Ok(()) => read == 0,
            Err(error) => {
                is_win32_error(&error, ERROR_BROKEN_PIPE.0)
                    || is_win32_error(&error, ERROR_NO_DATA.0)
                    || is_win32_error(&error, ERROR_PIPE_NOT_CONNECTED.0)
            }
        }
    }

    fn hold_without_reading(stop: &AtomicBool) {
        for _ in 0..1_000 {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn sample_activity() -> Activity {
        Activity {
            details: Some("OpenCode".into()),
            state: Some("Agent session".into()),
            ..Default::default()
        }
    }

    /// `PipeConnection` is not `Send` (it owns a raw Win32 handle), but the
    /// handle is process-wide and the mutex serializes all access.
    struct SendConnection(PipeConnection);

    unsafe impl Send for SendConnection {}

    // -- Existing tests ----------------------------------------------------

    #[test]
    fn recognizes_official_discord_basenames_in_any_layout() {
        // Squirrel `app-*` layouts.
        assert!(is_discord_image_path(
            r"C:\Users\a\AppData\Local\Discord\app-1.0.9270\Discord.exe"
        ));
        assert!(is_discord_image_path(
            r"C:\Users\a\AppData\Local\DiscordPTB\app-1.0.9270\DiscordPTB.exe"
        ));
        assert!(is_discord_image_path(
            r"C:\Users\a\AppData\Local\DiscordCanary\app-1.0.9270\DiscordCanary.exe"
        ));
        assert!(is_discord_image_path(
            r"C:\Users\a\AppData\Local\DiscordDevelopment\app-1.0.9270\DiscordDevelopment.exe"
        ));
        // Phoenix `phoenix-*` layouts, including the live-verified path.
        assert!(is_discord_image_path(
            r"C:\Users\fixture\AppData\Local\Discord\phoenix-2.0.101652\Discord.exe"
        ));
        assert!(is_discord_image_path(
            r"C:\Users\a\AppData\Local\DiscordPTB\phoenix-2.0.101652\DiscordPTB.exe"
        ));
        assert!(is_discord_image_path(
            r"C:\Users\a\AppData\Local\DiscordCanary\phoenix-2.0.101652\DiscordCanary.exe"
        ));
        assert!(is_discord_image_path(
            r"C:\Users\a\AppData\Local\DiscordDevelopment\phoenix-2.0.101652\DiscordDevelopment.exe"
        ));
        // Unversioned and custom-directory installs.
        assert!(is_discord_image_path(
            r"C:\Users\a\AppData\Local\Discord\Discord.exe"
        ));
        assert!(is_discord_image_path(r"D:\CustomApps\Discord.exe"));
    }

    #[test]
    fn rejects_non_discord_basenames_and_missing_executable_names() {
        assert!(!is_discord_image_path(
            r"C:\Users\fixture\AppData\Local\Discord\phoenix-2.0.101652\DiscordSystemHelper.exe"
        ));
        assert!(!is_discord_image_path(
            r"C:\Users\fixture\AppData\Local\Discord\phoenix-2.0.101652\Discord Helper (Crash Handler).exe"
        ));
        assert!(!is_discord_image_path(r"C:\discord\app-1\NotDiscord.exe"));
        assert!(!is_discord_image_path(""));
        assert!(!is_discord_image_path(
            r"C:\Users\a\AppData\Local\Discord\phoenix-2.0.101652\Discord"
        ));
        assert!(!is_discord_image_path(
            r"C:\Users\a\AppData\Local\Discord\phoenix-2.0.101652\"
        ));
    }

    // -- Real named-pipe tests --------------------------------------------

    #[test]
    fn handshake_and_activity_succeed_over_private_pipe() {
        let _lock = PIPE_TEST_LOCK.read().unwrap_or_else(|e| e.into_inner());
        let server = TestServer::start("success", 4_096, |handle, stop| {
            if !server_complete_handshake(handle, &stop) {
                return;
            }
            let Some(nonce) = server_read_activity_nonce(handle, &stop) else {
                return;
            };
            let _ = server_ack(handle, &nonce);
            server_wait_for_client_close(handle, &stop);
        });

        let mut connection =
            PipeConnection::connect_test_pipe(&server.path, APP_ID, 1_000).expect("handshake");
        assert_eq!(connection.poll(0).unwrap(), TransportHealth::Alive);
        connection
            .set_activity(std::process::id(), Some(&sample_activity()), 2_000)
            .expect("activity acknowledged");
        assert_eq!(connection.poll(0).unwrap(), TransportHealth::Alive);
        connection.shutdown();
        drop(connection);
        server.join();
        assert_eq!(active_reapers(), 0);
    }

    #[test]
    fn artwork_keys_are_snake_case_on_the_private_pipe() {
        use signal_core::activity::{ActivityAssets, ActivityTimestamps};

        let _lock = PIPE_TEST_LOCK.read().unwrap_or_else(|e| e.into_inner());
        let (capture, frames) = std::sync::mpsc::channel();
        let server = TestServer::start("artwork-wire", 4_096, move |handle, stop| {
            let Some(handshake) = server_read_frame(handle, &stop) else {
                return;
            };
            let _ = capture.send(handshake);
            if !server_write_frame(
                handle,
                signal_core::discord::framing::OP_FRAME,
                &json!({"cmd":"DISPATCH","evt":"READY","data":{"v":1}}),
            ) {
                return;
            }
            for _ in 0..3 {
                let Some((opcode, payload)) = server_read_frame(handle, &stop) else {
                    return;
                };
                let Some(nonce) = payload["nonce"].as_str().map(str::to_owned) else {
                    return;
                };
                let _ = capture.send((opcode, payload));
                if !server_ack(handle, &nonce) {
                    return;
                }
            }
            server_wait_for_client_close(handle, &stop);
        });
        let mut connection =
            PipeConnection::connect_test_pipe(&server.path, APP_ID, 1_000).expect("handshake");
        let (opcode, handshake) = frames
            .recv_timeout(SERVER_TIMEOUT)
            .expect("handshake frame");
        assert_eq!(opcode, signal_core::discord::framing::OP_HANDSHAKE);
        assert_eq!(handshake, json!({"v": 1, "client_id": APP_ID}));

        let artwork = ActivityAssets {
            large_image: Some("app_opencode".into()),
            large_text: Some("OpenCode".into()),
            small_image: Some("signal_neutral".into()),
            small_text: Some("SIGNAL".into()),
        };
        let mut activity = Activity {
            name: Some("OpenCode".into()),
            timestamps: Some(ActivityTimestamps {
                start: Some(1_790_000_000),
                end: None,
            }),
            assets: Some(artwork.clone()),
            activity_type: Some(0),
            ..Default::default()
        };
        let pid = std::process::id();
        connection
            .set_activity(pid, Some(&activity), 2_000)
            .expect("artwork acknowledged");
        activity.assets = Some(ActivityAssets {
            large_image: artwork.large_image,
            ..Default::default()
        });
        connection
            .set_activity(pid, Some(&activity), 3_000)
            .expect("sparse artwork acknowledged");
        connection
            .set_activity(pid, None, 4_000)
            .expect("clear acknowledged");
        connection.shutdown();
        server.join();

        let (opcode, full) = frames.recv_timeout(SERVER_TIMEOUT).expect("activity frame");
        assert_eq!(opcode, signal_core::discord::framing::OP_FRAME);
        assert_eq!(full["cmd"], "SET_ACTIVITY");
        assert_eq!(
            full["args"],
            json!({
                "pid": pid,
                "activity": {
                    "name": "OpenCode", "timestamps": {"start": 1_790_000_000}, "type": 0,
                    "assets": {
                        "large_image": "app_opencode", "large_text": "OpenCode",
                        "small_image": "signal_neutral", "small_text": "SIGNAL"
                    }
                }
            })
        );
        let (_, sparse) = frames.recv_timeout(SERVER_TIMEOUT).expect("sparse frame");
        assert_eq!(
            sparse["args"]["activity"]["assets"],
            json!({"large_image": "app_opencode"})
        );
        let (_, clear) = frames.recv_timeout(SERVER_TIMEOUT).expect("clear frame");
        assert_eq!(clear["args"], json!({"pid": pid, "activity": null}));
    }

    #[test]
    fn pending_write_under_backpressure_times_out_and_cancels() {
        let _lock = PIPE_TEST_LOCK.read().unwrap_or_else(|e| e.into_inner());
        let server = TestServer::start("backpressure", 1_024, |handle, stop| {
            if !server_complete_handshake(handle, &stop) {
                return;
            }
            // Never read the oversized write: the client's write eventually
            // pends on the full pipe buffer.
            hold_without_reading(&stop);
        });

        let mut connection =
            PipeConnection::connect_test_pipe(&server.path, APP_ID, 1_000).expect("handshake");
        let payload = vec![0x5Au8; 64 * 1024];
        let started = Instant::now();
        let result = connection.write_for_test(&payload, Duration::from_millis(250));
        let elapsed = started.elapsed();
        assert!(
            matches!(result, Err(ref error) if error.kind == TransportErrorKind::Timeout),
            "expected a write timeout, got {result:?}"
        );
        assert!(
            elapsed < Duration::from_secs(5),
            "write cancellation took {elapsed:?}"
        );
        assert_eq!(connection.poll(0).unwrap(), TransportHealth::Closed);
        drop(connection);
        assert!(
            wait_for_reapers(Duration::from_secs(3)),
            "reaper did not settle"
        );
        assert_eq!(active_reapers(), 0);
        server.join();
    }

    #[test]
    fn read_without_server_data_times_out() {
        let _lock = PIPE_TEST_LOCK.read().unwrap_or_else(|e| e.into_inner());
        let server = TestServer::start("read-timeout", 4_096, |handle, stop| {
            if !server_complete_handshake(handle, &stop) {
                return;
            }
            hold_without_reading(&stop);
        });

        let mut connection =
            PipeConnection::connect_test_pipe(&server.path, APP_ID, 1_000).expect("handshake");
        let started = Instant::now();
        let result = connection.read_for_test(Duration::from_millis(150));
        let elapsed = started.elapsed();
        assert!(
            matches!(result, Err(ref error) if error.kind == TransportErrorKind::Timeout),
            "expected a read timeout, got {result:?}"
        );
        assert!(
            elapsed < Duration::from_secs(5),
            "read cancellation took {elapsed:?}"
        );
        assert_eq!(connection.poll(0).unwrap(), TransportHealth::Closed);
        drop(connection);
        assert!(wait_for_reapers(Duration::from_secs(3)));
        server.join();
    }

    #[test]
    fn zero_remaining_deadline_cancels_pending_read() {
        let _lock = PIPE_TEST_LOCK.read().unwrap_or_else(|e| e.into_inner());
        let server = TestServer::start("zero-deadline", 4_096, |handle, stop| {
            if !server_complete_handshake(handle, &stop) {
                return;
            }
            hold_without_reading(&stop);
        });

        let mut connection =
            PipeConnection::connect_test_pipe(&server.path, APP_ID, 1_000).expect("handshake");
        let started = Instant::now();
        let result = connection.read_for_test(Duration::ZERO);
        let elapsed = started.elapsed();
        assert!(
            matches!(result, Err(ref error) if error.kind == TransportErrorKind::Timeout),
            "expected a timeout for a zero deadline, got {result:?}"
        );
        assert!(
            elapsed < Duration::from_secs(5),
            "zero-deadline cancellation took {elapsed:?}"
        );
        assert_eq!(connection.poll(0).unwrap(), TransportHealth::Closed);
        drop(connection);
        assert!(wait_for_reapers(Duration::from_secs(3)));
        server.join();
    }

    #[test]
    fn peer_disconnect_is_reported_closed_by_poll() {
        let _lock = PIPE_TEST_LOCK.read().unwrap_or_else(|e| e.into_inner());
        let server = TestServer::start("peer-close", 4_096, |handle, stop| {
            let _ = server_complete_handshake(handle, &stop);
            // Returning closes the server handle.
        });

        let mut connection =
            PipeConnection::connect_test_pipe(&server.path, APP_ID, 1_000).expect("handshake");
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if connection.poll(0).unwrap() == TransportHealth::Closed {
                break;
            }
            assert!(Instant::now() < deadline, "peer close was not observed");
            thread::sleep(Duration::from_millis(10));
        }
        assert!(connection.session_closed);
        drop(connection);
        server.join();
    }

    #[test]
    fn protocol_close_frame_is_reported_closed_by_poll() {
        let _lock = PIPE_TEST_LOCK.read().unwrap_or_else(|e| e.into_inner());
        let server = TestServer::start("protocol-close", 4_096, |handle, stop| {
            if !server_complete_handshake(handle, &stop) {
                return;
            }
            let _ = server_write_frame(
                handle,
                signal_core::discord::framing::OP_CLOSE,
                &json!({"code": 4000, "message": "test close"}),
            );
            // Keep the OS handle open deliberately: the client must report
            // Closed from the protocol frame alone.
            server_wait_for_client_close(handle, &stop);
        });

        let mut connection =
            PipeConnection::connect_test_pipe(&server.path, APP_ID, 1_000).expect("handshake");
        assert_eq!(connection.poll(0).unwrap(), TransportHealth::Closed);
        // The protocol close is independent of the OS handle state.
        assert!(connection.handle.is_some());
        assert!(connection.session_closed);
        connection.shutdown();
        assert!(connection.handle.is_none());
        drop(connection);
        server.join();
    }

    #[test]
    fn cancellation_racing_completion_settles_cleanly() {
        let _lock = PIPE_TEST_LOCK.read().unwrap_or_else(|e| e.into_inner());
        for (index, delay_ms) in [0u64, 2, 8, 15, 25, 40].into_iter().enumerate() {
            let tag = format!("race-{index}");
            let server = TestServer::start(&tag, 4_096, move |handle, stop| {
                if !server_complete_handshake(handle, &stop) {
                    return;
                }
                thread::sleep(Duration::from_millis(delay_ms));
                // A plain unknown frame: it must not trigger a PONG reply, so
                // the server stays open until the client sends OP_CLOSE.
                let _ = server_write_frame(
                    handle,
                    signal_core::discord::framing::OP_FRAME,
                    &json!({"cmd":"DISPATCH","evt":"RACE","data":{"round":index}}),
                );
                server_wait_for_client_close(handle, &stop);
            });

            let mut connection =
                PipeConnection::connect_test_pipe(&server.path, APP_ID, 1_000).expect("handshake");
            let result = connection.read_for_test(Duration::from_millis(18));
            match result {
                Ok(Some(bytes)) => {
                    assert!(!bytes.is_empty(), "completed read returned no bytes");
                    assert_eq!(connection.poll(0).unwrap(), TransportHealth::Alive);
                }
                Err(ref error) => assert_eq!(
                    error.kind,
                    TransportErrorKind::Timeout,
                    "race {index} failed: {error:?}"
                ),
                Ok(None) => panic!("unexpected EOF during cancellation race"),
            }
            drop(connection);
            assert!(
                wait_for_reapers(Duration::from_secs(3)),
                "reaper did not settle after race {index}"
            );
            server.join();
        }
        assert_eq!(active_reapers(), 0);
    }

    #[test]
    fn cancel_of_completed_operation_settles_via_get_overlapped_result() {
        let _lock = PIPE_TEST_LOCK.read().unwrap_or_else(|e| e.into_inner());
        let server = TestServer::start("completed-cancel", 4_096, |handle, stop| {
            // No handshake: the client opens the raw pipe and submits a read.
            let _ = server_write_frame(
                handle,
                signal_core::discord::framing::OP_PING,
                &json!({"already": "complete"}),
            );
            hold_without_reading(&stop);
        });

        let handle = open_pipe(&server.path).expect("open raw test pipe");
        let event = create_manual_event().expect("event");
        let mut op = PendingOp::read(handle, event, 256);
        assert!(matches!(
            op.submit(),
            SubmitResult::Immediate | SubmitResult::Pending
        ));
        let wait = unsafe { WaitForSingleObject(event, 5_000) };
        assert_eq!(wait.0, WAIT_OBJECT_0.0, "read did not complete");

        // The operation is already complete. CancelIoEx is expected to report
        // ERROR_NOT_FOUND, meaning "nothing pending to cancel"; completion must
        // still be established through the event/GetOverlappedResult rather
        // than assumed.
        let cancel = unsafe { CancelIoEx(handle, Some(op.overlapped_ref() as *const OVERLAPPED)) };
        let cancel_code = unsafe { GetLastError().0 };
        eprintln!(
            "CancelIoEx after completion: ok={} code={}",
            cancel.is_ok(),
            cancel_code
        );
        if cancel.is_err() {
            assert_eq!(
                cancel_code, ERROR_NOT_FOUND.0,
                "unexpected CancelIoEx error"
            );
        }
        let completion = op.query_completion();
        match completion {
            Completion::Success(transferred) => assert!(transferred > 0),
            Completion::Cancelled => {}
            other => panic!("unexpected completion after cancel race: {other:?}"),
        }
        op.release(false);
        server.join();
    }

    #[test]
    fn forced_unresolved_operation_is_reaped() {
        let _lock = PIPE_TEST_LOCK.read().unwrap_or_else(|e| e.into_inner());
        let server = TestServer::start("reaper", 4_096, |handle, stop| {
            if !server_complete_handshake(handle, &stop) {
                return;
            }
            hold_without_reading(&stop);
        });

        let mut connection =
            PipeConnection::connect_test_pipe(&server.path, APP_ID, 1_000).expect("handshake");
        let mut op = connection.start_pending_read_for_test(64);
        assert_eq!(op.state_for_test(), OpState::Pending);
        op.request_cancel_for_test();
        assert_eq!(op.state_for_test(), OpState::CancellationRequested);
        transfer_to_reaper(op);
        assert!(
            wait_for_reapers(Duration::from_secs(5)),
            "reaper did not settle a cancelled pending operation"
        );
        assert_eq!(active_reapers(), 0, "reaper registry should be empty");
        connection.session_closed = true;
        drop(connection);
        server.join();
    }

    #[test]
    fn repeated_cancellation_does_not_grow_reapers_or_handles() {
        let _lock = PIPE_TEST_LOCK.write().unwrap_or_else(|e| e.into_inner());
        let _ = wait_for_reapers(Duration::from_secs(3));
        let baseline = process_handle_count();
        for index in 0..4 {
            let tag = format!("repeat-cancel-{index}");
            let server = TestServer::start(&tag, 4_096, |handle, stop| {
                if !server_complete_handshake(handle, &stop) {
                    return;
                }
                hold_without_reading(&stop);
            });
            let mut connection =
                PipeConnection::connect_test_pipe(&server.path, APP_ID, 1_000).expect("handshake");
            let result = connection.read_for_test(Duration::from_millis(40));
            assert!(
                matches!(result, Err(ref error) if error.kind == TransportErrorKind::Timeout),
                "cycle {index} did not time out: {result:?}"
            );
            drop(connection);
            assert!(
                wait_for_reapers(Duration::from_secs(3)),
                "cycle {index} left a reaper"
            );
            server.join();
        }
        let after = process_handle_count();
        assert_eq!(active_reapers(), 0);
        assert!(
            after <= baseline + 1,
            "handle count grew from {baseline} to {after} across cancellation cycles"
        );
    }

    #[test]
    fn shutdown_during_pending_write_is_bounded() {
        let _lock = PIPE_TEST_LOCK.read().unwrap_or_else(|e| e.into_inner());
        let server = TestServer::start("shutdown-pending", 1_024, |handle, stop| {
            if !server_complete_handshake(handle, &stop) {
                return;
            }
            hold_without_reading(&stop);
        });

        let connection =
            PipeConnection::connect_test_pipe(&server.path, APP_ID, 1_000).expect("handshake");
        let shared = Arc::new(Mutex::new(SendConnection(connection)));
        let worker_shared = Arc::clone(&shared);
        let worker = thread::spawn(move || {
            let mut guard = worker_shared.lock().expect("connection lock");
            guard
                .0
                .write_for_test(&vec![0x7Bu8; 64 * 1024], Duration::from_millis(250))
        });

        thread::sleep(Duration::from_millis(50));
        let started = Instant::now();
        {
            let mut guard = shared.lock().expect("connection lock");
            guard.0.shutdown();
        }
        let shutdown_elapsed = started.elapsed();

        let result = worker.join().expect("writer thread");
        assert!(
            matches!(result, Err(ref error) if error.kind == TransportErrorKind::Timeout),
            "expected the pending write to time out, got {result:?}"
        );
        assert!(
            shutdown_elapsed < Duration::from_secs(5),
            "shutdown with pending I/O took {shutdown_elapsed:?}"
        );
        assert!(wait_for_reapers(Duration::from_secs(3)));
        drop(shared);
        server.join();
    }

    #[test]
    fn invalid_app_id_closes_the_opened_pipe() {
        let _handle_lock = crate::platform::windows::NATIVE_TEST_HANDLE_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _lock = PIPE_TEST_LOCK.write().unwrap_or_else(|e| e.into_inner());
        // Warm up allocator and harness state before taking the handle baseline.
        {
            let warmup = TestServer::start("invalid-app-id-warmup", 4_096, |handle, stop| {
                if server_complete_handshake(handle, &stop) {
                    server_wait_for_client_close(handle, &stop);
                }
            });
            let connection =
                PipeConnection::connect_test_pipe(&warmup.path, APP_ID, 1_000).expect("handshake");
            drop(connection);
            warmup.join();
        }
        assert!(wait_for_reapers(Duration::from_secs(3)));
        let baseline = process_handle_count();

        let saw_broken_pipe = Arc::new(AtomicBool::new(false));
        let server_saw_broken_pipe = Arc::clone(&saw_broken_pipe);
        let server = TestServer::start("invalid-app-id", 4_096, move |handle, stop| {
            // The client opens the pipe, then rejects the application ID and
            // must close the handle without sending a handshake.
            let observed = server_wait_for_peer_eof(handle, &stop, SERVER_TIMEOUT);
            server_saw_broken_pipe.store(observed, Ordering::SeqCst);
        });
        let error = PipeConnection::connect_test_pipe(&server.path, "not-an-app-id", 1_000)
            .err()
            .expect("invalid app id must be rejected");
        assert_eq!(error.kind, TransportErrorKind::Fatal);

        let eof_deadline = Instant::now() + SERVER_TIMEOUT;
        while !saw_broken_pipe.load(Ordering::SeqCst) && Instant::now() < eof_deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(
            saw_broken_pipe.load(Ordering::SeqCst),
            "server did not observe peer EOF / ERROR_BROKEN_PIPE before join"
        );
        server.join();
        assert!(wait_for_reapers(Duration::from_secs(3)));
        let after = process_handle_count();
        assert!(
            after <= baseline + 1,
            "invalid app id leaked a pipe handle ({baseline} -> {after})"
        );
    }

    #[test]
    fn rejected_pipe_candidates_are_closed_and_scan_continues() {
        let _lock = PIPE_TEST_LOCK.read().unwrap_or_else(|e| e.into_inner());
        let saw_eof_first = Arc::new(AtomicBool::new(false));
        let saw_eof_second = Arc::new(AtomicBool::new(false));
        let flag_first = Arc::clone(&saw_eof_first);
        let flag_second = Arc::clone(&saw_eof_second);
        let server_one = TestServer::start("reject-scan-1", 4_096, move |handle, stop| {
            // The test process is not Discord.exe, so verification must reject
            // this candidate, close its handle, and move on.
            let observed = server_wait_for_peer_eof(handle, &stop, SERVER_TIMEOUT);
            flag_first.store(observed, Ordering::SeqCst);
        });
        let server_two = TestServer::start("reject-scan-2", 4_096, move |handle, stop| {
            let observed = server_wait_for_peer_eof(handle, &stop, SERVER_TIMEOUT);
            flag_second.store(observed, Ordering::SeqCst);
        });

        let error = PipeConnection::connect_candidates(
            [server_one.path.clone(), server_two.path.clone()],
            APP_ID,
            1_000,
        )
        .err()
        .expect("unrecognized pipe servers must not connect");

        assert_eq!(error.kind, TransportErrorKind::Unavailable);
        assert_eq!(
            error.message,
            "Discord is not running or local IPC is unavailable"
        );

        let eof_deadline = Instant::now() + SERVER_TIMEOUT;
        while (!saw_eof_first.load(Ordering::SeqCst) || !saw_eof_second.load(Ordering::SeqCst))
            && Instant::now() < eof_deadline
        {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(
            saw_eof_first.load(Ordering::SeqCst),
            "first rejected pipe handle was not closed"
        );
        assert!(
            saw_eof_second.load(Ordering::SeqCst),
            "second rejected pipe handle was not closed"
        );
        server_one.join();
        server_two.join();
    }

    #[test]
    fn repeated_connect_disconnect_cycles_do_not_leak_handles() {
        let _lock = PIPE_TEST_LOCK.write().unwrap_or_else(|e| e.into_inner());
        // Warm up allocator and harness state before the baseline.
        {
            let warmup = TestServer::start("cycle-warmup", 4_096, |handle, stop| {
                if server_complete_handshake(handle, &stop) {
                    server_wait_for_client_close(handle, &stop);
                }
            });
            let connection =
                PipeConnection::connect_test_pipe(&warmup.path, APP_ID, 1_000).expect("handshake");
            drop(connection);
            warmup.join();
        }
        assert!(wait_for_reapers(Duration::from_secs(3)));
        let baseline = process_handle_count();

        for index in 0..5 {
            let tag = format!("cycle-{index}");
            let server = TestServer::start(&tag, 4_096, |handle, stop| {
                if server_complete_handshake(handle, &stop) {
                    server_wait_for_client_close(handle, &stop);
                }
            });
            let mut connection =
                PipeConnection::connect_test_pipe(&server.path, APP_ID, 1_000).expect("handshake");
            assert_eq!(connection.poll(0).unwrap(), TransportHealth::Alive);
            connection.shutdown();
            assert!(connection.handle.is_none());
            drop(connection);
            server.join();
        }

        assert!(wait_for_reapers(Duration::from_secs(3)));
        let after = process_handle_count();
        assert!(
            after <= baseline + 1,
            "handle count grew from {baseline} to {after} across connect cycles"
        );
    }

    #[test]
    fn wrong_nonce_ack_is_ignored() {
        let _lock = PIPE_TEST_LOCK.read().unwrap_or_else(|e| e.into_inner());
        let server = TestServer::start("wrong-nonce", 4_096, |handle, stop| {
            if !server_complete_handshake(handle, &stop) {
                return;
            }
            let Some(nonce) = server_read_activity_nonce(handle, &stop) else {
                return;
            };
            // A stale/foreign acknowledgement must not satisfy the wait.
            let _ = server_ack(handle, "signal-wrong-nonce");
            thread::sleep(Duration::from_millis(30));
            let _ = server_ack(handle, &nonce);
            server_wait_for_client_close(handle, &stop);
        });

        let mut connection =
            PipeConnection::connect_test_pipe(&server.path, APP_ID, 1_000).expect("handshake");
        connection
            .set_activity(std::process::id(), Some(&sample_activity()), 2_000)
            .expect("correct nonce is eventually acknowledged");
        connection.shutdown();
        drop(connection);
        server.join();
    }

    #[test]
    fn missing_clear_acknowledgement_times_out_within_budget() {
        let _lock = PIPE_TEST_LOCK.read().unwrap_or_else(|e| e.into_inner());
        let server = TestServer::start("missing-ack", 4_096, |handle, stop| {
            if !server_complete_handshake(handle, &stop) {
                return;
            }
            let Some(nonce) = server_read_activity_nonce(handle, &stop) else {
                return;
            };
            let _ = nonce;
            // Consume the clear but never acknowledge it. The client must
            // report a bounded timeout, not success.
            server_wait_for_client_close(handle, &stop);
        });

        let mut connection =
            PipeConnection::connect_test_pipe(&server.path, APP_ID, 1_000).expect("handshake");
        let started = Instant::now();
        let error = connection
            .set_activity(std::process::id(), None, 2_000)
            .expect_err("a missing acknowledgement must not succeed");
        assert_eq!(error.kind, TransportErrorKind::Timeout);
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "clear acknowledgement wait was not bounded: {:?}",
            started.elapsed()
        );
        connection.shutdown();
        drop(connection);
        server.join();
    }

    #[test]
    fn fragmented_frame_input_still_decodes() {
        let _lock = PIPE_TEST_LOCK.read().unwrap_or_else(|e| e.into_inner());
        let server = TestServer::start("fragmented", 4_096, |handle, stop| {
            let Some((opcode, _)) = server_read_frame(handle, &stop) else {
                return;
            };
            if opcode != signal_core::discord::framing::OP_HANDSHAKE {
                return;
            }
            let frame = encode_frame(
                signal_core::discord::framing::OP_FRAME,
                &json!({"cmd":"DISPATCH","evt":"READY","data":{"v":1}}),
            )
            .expect("READY frame");
            let split_a = 1;
            let split_b = frame.len() / 2;
            let _ = server_write_raw(handle, &frame[..split_a]);
            thread::sleep(Duration::from_millis(20));
            let _ = server_write_raw(handle, &frame[split_a..split_b]);
            thread::sleep(Duration::from_millis(20));
            let _ = server_write_raw(handle, &frame[split_b..]);
            server_wait_for_client_close(handle, &stop);
        });

        let mut connection = PipeConnection::connect_test_pipe(&server.path, APP_ID, 1_000)
            .expect("fragmented handshake decodes");
        assert_eq!(connection.poll(0).unwrap(), TransportHealth::Alive);
        connection.shutdown();
        drop(connection);
        server.join();
    }

    #[test]
    fn private_pipe_reconnect_recovers_after_peer_close() {
        let _lock = PIPE_TEST_LOCK.write().unwrap_or_else(|e| e.into_inner());
        // Warm up allocator and harness state before taking the handle baseline.
        {
            let warmup = TestServer::start("reconnect-warmup", 4_096, |handle, stop| {
                if server_complete_handshake(handle, &stop) {
                    server_wait_for_client_close(handle, &stop);
                }
            });
            let connection =
                PipeConnection::connect_test_pipe(&warmup.path, APP_ID, 1_000).expect("handshake");
            drop(connection);
            warmup.join();
        }
        assert!(wait_for_reapers(Duration::from_secs(3)));
        let baseline = process_handle_count();

        let server1 = TestServer::start("reconnect-close", 4_096, |handle, stop| {
            let _ = server_complete_handshake(handle, &stop);
            // Returning closes the server handle immediately.
        });
        let mut conn1 =
            PipeConnection::connect_test_pipe(&server1.path, APP_ID, 1_000).expect("handshake");
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if conn1.poll(0).unwrap() == TransportHealth::Closed {
                break;
            }
            assert!(Instant::now() < deadline, "peer close was not observed");
            thread::sleep(Duration::from_millis(10));
        }
        conn1.shutdown();
        drop(conn1);
        server1.join();

        let server2 = TestServer::start("reconnect-recover", 4_096, |handle, stop| {
            if !server_complete_handshake(handle, &stop) {
                return;
            }
            let Some(nonce) = server_read_activity_nonce(handle, &stop) else {
                return;
            };
            let _ = server_ack(handle, &nonce);
            server_wait_for_client_close(handle, &stop);
        });
        let mut conn2 = PipeConnection::connect_test_pipe(&server2.path, APP_ID, 2_000)
            .expect("reconnect handshake");
        assert_eq!(conn2.poll(0).unwrap(), TransportHealth::Alive);
        conn2
            .set_activity(std::process::id(), Some(&sample_activity()), 3_000)
            .expect("activity after reconnect");
        conn2.shutdown();
        drop(conn2);
        server2.join();

        assert!(wait_for_reapers(Duration::from_secs(3)));
        assert_eq!(active_reapers(), 0);
        let after = process_handle_count();
        assert!(
            after <= baseline + 1,
            "reconnect cycle leaked handles ({baseline} -> {after})"
        );
    }

    fn _assert_fixture_types() {
        // Keeps the fixture imports obviously used even if a test is edited.
        let _ = ERROR_PIPE_CONNECTED.0;
    }
}
