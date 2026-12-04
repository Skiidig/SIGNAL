//! Compatibility re-export. The publication gate lives in `signal-core` because
//! the publisher itself must acquire the permit after a blocking handshake and
//! immediately before transport dispatch.

pub use signal_core::publication::PublicationGate;
