//! Switches between the labelled simulated transport and the real Discord pipe
//! without letting the rest of the app depend on either.

use std::sync::{Arc, Mutex};

use signal_core::activity::Activity;
use signal_core::config::TransportMode;
use signal_core::discord::mock::{
    DiscordTransport, MockTransport, TransportError, TransportErrorKind, TransportHealth,
};

use crate::platform::pipe::PipeConnection;

#[derive(Clone, Debug, Default)]
pub struct TransportTelemetry {
    pub mock_connects: u64,
    pub mock_sends: u64,
    pub live_connects: u64,
    pub live_sends: u64,
    pub last_error: Option<String>,
}

pub struct AppTransport {
    mode: TransportMode,
    mock: MockTransport,
    live: Option<PipeConnection>,
    telemetry: Arc<Mutex<TransportTelemetry>>,
}

impl AppTransport {
    pub fn new(mode: TransportMode, telemetry: Arc<Mutex<TransportTelemetry>>) -> Self {
        Self {
            mode: signal_core::capabilities::effective_transport(mode),
            mock: MockTransport::new(),
            live: None,
            telemetry,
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

    fn note_error(&self, error: &TransportError) {
        if let Ok(mut telemetry) = self.telemetry.lock() {
            telemetry.last_error = Some(error.message.clone());
        }
    }
}

impl DiscordTransport for AppTransport {
    fn connect(&mut self, app_id: &str, now_ms: i64) -> Result<(), TransportError> {
        match self.mode {
            TransportMode::Mock => {
                let result = self.mock.connect(app_id, now_ms);
                if result.is_ok() {
                    if let Ok(mut telemetry) = self.telemetry.lock() {
                        telemetry.mock_connects += 1;
                    }
                }
                result
            }
            TransportMode::Live => match PipeConnection::connect(app_id, now_ms) {
                Ok(connection) => {
                    self.live = Some(connection);
                    if let Ok(mut telemetry) = self.telemetry.lock() {
                        telemetry.live_connects += 1;
                    }
                    Ok(())
                }
                Err(error) => {
                    self.note_error(&error);
                    Err(error)
                }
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
            TransportMode::Mock => {
                let result = self.mock.send_activity(pid, activity, now_ms);
                if result.is_ok() {
                    if let Ok(mut telemetry) = self.telemetry.lock() {
                        telemetry.mock_sends += 1;
                    }
                }
                result
            }
            TransportMode::Live => {
                let Some(connection) = self.live.as_mut() else {
                    return Err(TransportError::new(
                        TransportErrorKind::Io,
                        "Discord pipe is not connected",
                    ));
                };
                match connection.set_activity(pid, activity, now_ms) {
                    Ok(()) => {
                        if let Ok(mut telemetry) = self.telemetry.lock() {
                            telemetry.live_sends += 1;
                        }
                        Ok(())
                    }
                    Err(error) => {
                        self.note_error(&error);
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
                        self.note_error(&error);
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
        let telemetry = Arc::new(Mutex::new(TransportTelemetry::default()));
        let mut transport = AppTransport::new(TransportMode::Live, telemetry.clone());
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
        let telemetry = telemetry.lock().unwrap();
        assert_eq!(telemetry.mock_connects, 2);
        assert_eq!(telemetry.mock_sends, 1);
        assert_eq!(telemetry.live_connects, 0);
    }

    #[cfg(feature = "live-discord")]
    #[test]
    fn live_feature_keeps_construction_offline_until_connect() {
        let telemetry = Arc::new(Mutex::new(TransportTelemetry::default()));
        let mut transport = AppTransport::new(TransportMode::Live, telemetry.clone());
        assert!(!transport.is_simulated());
        // Construction must not open a pipe.
        assert_eq!(telemetry.lock().unwrap().live_connects, 0);
        assert_eq!(telemetry.lock().unwrap().mock_connects, 0);
        transport.shutdown(1);
    }
}
