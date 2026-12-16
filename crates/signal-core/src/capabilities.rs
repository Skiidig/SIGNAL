//! Build-level publication capability.
//!
//! The overnight engineering build is deliberately incapable of reaching a real
//! Discord endpoint. This is a compile-time boundary, not a settings toggle: a
//! configuration file, a stale UI snapshot or a test fixture cannot turn live
//! publication on. A separately authorized supervised build may opt in with the
//! `live-discord` Cargo feature after review.

use crate::config::TransportMode;

/// False in every default build, including release candidates produced by this
/// task. The supervisor must pass `--features live-discord` explicitly.
pub const LIVE_PUBLICATION_AUTHORIZED: bool = cfg!(feature = "live-discord");

/// Human-readable statement used by the dashboard and diagnostics.
pub const PUBLICATION_SCOPE: &str = if LIVE_PUBLICATION_AUTHORIZED {
    "Live publication build (supervised authorization)"
} else {
    "Preview / mock build — live Discord publication disabled"
};

/// Clamp a requested transport to what this build may actually do. A live
/// request in an offline build becomes a labelled mock; it never silently
/// falls back after a mock error.
pub fn effective_transport(requested: TransportMode) -> TransportMode {
    if LIVE_PUBLICATION_AUTHORIZED {
        requested
    } else {
        TransportMode::Mock
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(feature = "live-discord"))]
    #[test]
    #[allow(clippy::assertions_on_constants)]
    fn default_build_cannot_publish_live() {
        assert!(!LIVE_PUBLICATION_AUTHORIZED);
        assert_eq!(
            effective_transport(TransportMode::Live),
            TransportMode::Mock
        );
        assert_eq!(
            effective_transport(TransportMode::Mock),
            TransportMode::Mock
        );
        assert!(PUBLICATION_SCOPE.contains("disabled"));
    }

    #[cfg(feature = "live-discord")]
    #[test]
    #[allow(clippy::assertions_on_constants)]
    fn live_feature_only_permits_a_requested_live_transport() {
        assert!(LIVE_PUBLICATION_AUTHORIZED);
        assert_eq!(
            effective_transport(TransportMode::Live),
            TransportMode::Live
        );
        assert_eq!(
            effective_transport(TransportMode::Mock),
            TransportMode::Mock
        );
        assert!(PUBLICATION_SCOPE.contains("Live publication"));
    }
}
