//! Switches between the labelled simulated transport and the real Discord pipe
//! without letting the rest of the app depend on either.

use signal_core::activity::Activity;
use signal_core::config::TransportMode;
use signal_core::discord::mock::{
    DiscordTransport, MockTransport, TransportError, TransportErrorKind, TransportHealth,
};

use crate::platform::pipe::PipeConnection;

pub struct AppTransport {
    mode: TransportMode,
    mock: MockTransport,
    live: Option<PipeConnection>,
}

impl AppTransport {
    pub fn new(mode: TransportMode) -> Self {
        Self {
            mode: signal_core::capabilities::effective_transport(mode),
            mock: MockTransport::new(),
            live: None,
        }
    }

    pub fn set_mode(&mut self, mode: TransportMode, now_ms: i64) -> bool {
        let mode = signal_core::capabilities::effective_transport(mode);
        if self.mode == mode {
            return false;
        }
        self.shutdown(now_ms);
        self.mode = mode;
        true
    }
}

impl DiscordTransport for AppTransport {
    fn connect(&mut self, app_id: &str, now_ms: i64) -> Result<(), TransportError> {
        match self.mode {
            TransportMode::Mock => self.mock.connect(app_id, now_ms),
            TransportMode::Live => match PipeConnection::connect(app_id, now_ms) {
                Ok(connection) => {
                    self.live = Some(connection);
                    Ok(())
                }
                Err(error) => Err(error),
            },
        }
    }

    fn send_activity(
        &mut self,
        pid: u32,
        activity: Option<&Activity>,
        now_ms: i64,
    ) -> Result<(), TransportError> {
        match self.mode {
            TransportMode::Mock => self.mock.send_activity(pid, activity, now_ms),
            TransportMode::Live => {
                let Some(connection) = self.live.as_mut() else {
                    return Err(TransportError::new(
                        TransportErrorKind::Io,
                        "Discord pipe is not connected",
                    ));
                };
                match connection.set_activity(pid, activity, now_ms) {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        self.live = None;
                        Err(error)
                    }
                }
            }
        }
    }

    fn shutdown(&mut self, _now_ms: i64) {
        match self.mode {
            TransportMode::Mock => self.mock.shutdown(_now_ms),
            TransportMode::Live => {
                if let Some(mut connection) = self.live.take() {
                    connection.shutdown();
                }
            }
        }
    }

    fn poll(&mut self, now_ms: i64) -> Result<TransportHealth, TransportError> {
        match self.mode {
            TransportMode::Mock => self.mock.poll(now_ms),
            TransportMode::Live => {
                let Some(connection) = self.live.as_mut() else {
                    return Ok(TransportHealth::Closed);
                };
                match connection.poll(now_ms) {
                    Ok(health) => {
                        if health == TransportHealth::Closed {
                            self.live = None;
                        }
                        Ok(health)
                    }
                    Err(error) => {
                        self.live = None;
                        Err(error)
                    }
                }
            }
        }
    }

    fn is_simulated(&self) -> bool {
        self.mode == TransportMode::Mock
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(feature = "live-discord"))]
    #[test]
    fn offline_build_clamps_a_live_request_to_the_mock_transport() {
        use crate::platform::pipe::SPY_PIPE_OPENS;

        SPY_PIPE_OPENS.set(Some(0));
        let mut transport = AppTransport::new(TransportMode::Live);
        assert!(transport.is_simulated());
        assert!(!transport.set_mode(TransportMode::Live, 1));
        assert!(transport.is_simulated());
        assert!(transport.connect("000000000000000000", 1).is_ok());
        assert!(transport.send_activity(1, None, 2).is_ok());
        transport.shutdown(3);
        assert!(transport.connect("000000000000000000", 4).is_ok());
        assert!(transport.poll(5).is_ok());
        transport.shutdown(6);
        assert_eq!(SPY_PIPE_OPENS.replace(None), Some(0));
    }

    #[cfg(feature = "live-discord")]
    #[test]
    fn live_feature_keeps_construction_offline_until_connect() {
        use crate::platform::pipe::SPY_PIPE_OPENS;

        SPY_PIPE_OPENS.set(Some(0));
        let mut transport = AppTransport::new(TransportMode::Live);
        assert!(!transport.is_simulated());
        // Construction must not open a pipe.
        assert_eq!(SPY_PIPE_OPENS.with(|attempts| attempts.get()), Some(0));
        transport.shutdown(1);
        assert_eq!(SPY_PIPE_OPENS.replace(None), Some(0));
    }
}
