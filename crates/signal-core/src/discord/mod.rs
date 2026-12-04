//! Discord local RPC transport primitives.
//!
//! The frontend never touches this module. Adapters never publish. A single
//! transport worker owns the pipe and only sends activities produced by the
//! arbitration engine.

pub mod backoff;
pub mod framing;
pub mod mock;
pub mod publisher;
pub mod rate;
pub mod session;

pub use framing::{decode_frame, encode_frame, FrameDecoder, MAX_FRAME_BYTES};
pub use session::{RpcSession, SessionEvent, SessionState};
