//! Stateful RPC session: handshake, activity commands, incoming frame handling.
//! The transport owns the pipe; this type owns protocol correctness and never
//! exposes Discord user data.

use std::collections::VecDeque;

use serde_json::{json, Value};

use crate::activity::Activity;
use crate::config::is_valid_app_id;
use crate::discord::framing::{encode_frame, OP_CLOSE, OP_FRAME, OP_HANDSHAKE, OP_PING, OP_PONG};
use crate::privacy::redact_log_line;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    AwaitingReady,
    Ready,
    Closed,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SessionEvent {
    Ready,
    ActivityAcknowledged {
        nonce: String,
    },
    ActivityError {
        nonce: Option<String>,
        code: Option<i64>,
        message: String,
    },
    Pong(Value),
    Closed {
        code: Option<i64>,
        message: String,
    },
    RpcError {
        code: Option<i64>,
        message: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionError {
    InvalidAppId,
    NotReady,
    Encode,
    NotConnected,
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionError::InvalidAppId => write!(f, "Discord application ID is invalid"),
            SessionError::NotReady => write!(f, "Discord session is not ready"),
            SessionError::Encode => write!(f, "could not encode the Discord frame"),
            SessionError::NotConnected => write!(f, "Discord is not connected"),
        }
    }
}

impl std::error::Error for SessionError {}

#[derive(Clone, Debug)]
pub struct RpcSession {
    app_id: String,
    state: SessionState,
    nonce_prefix: i64,
    nonce_counter: u64,
    pending: VecDeque<String>,
}

impl RpcSession {
    pub fn new(app_id: &str, now_ms: i64) -> Result<Self, SessionError> {
        if !is_valid_app_id(app_id) {
            return Err(SessionError::InvalidAppId);
        }
        Ok(Self {
            app_id: app_id.to_string(),
            state: SessionState::AwaitingReady,
            nonce_prefix: now_ms.max(1),
            nonce_counter: 0,
            pending: VecDeque::new(),
        })
    }

    pub fn app_id(&self) -> &str {
        &self.app_id
    }

    pub fn state(&self) -> SessionState {
        self.state
    }

    pub fn is_ready(&self) -> bool {
        self.state == SessionState::Ready
    }

    pub fn handshake_frame(&self) -> Result<Vec<u8>, SessionError> {
        encode_frame(
            OP_HANDSHAKE,
            &json!({
                "v": 1,
                "client_id": self.app_id,
            }),
        )
        .map_err(|_| SessionError::Encode)
    }

    /// Build a SET_ACTIVITY frame. `activity = None` clears SIGNAL's own
    /// activity. The pid is SIGNAL's own process ID, as required by Discord.
    pub fn activity_frame(
        &mut self,
        pid: u32,
        activity: Option<&Activity>,
        now_ms: i64,
    ) -> Result<(String, Vec<u8>), SessionError> {
        if self.state != SessionState::Ready {
            return Err(SessionError::NotReady);
        }
        if pid == 0 {
            return Err(SessionError::InvalidAppId);
        }
        self.nonce_counter = self.nonce_counter.saturating_add(1);
        let nonce = format!(
            "signal-{}-{}-{}",
            self.nonce_prefix, now_ms, self.nonce_counter
        );
        self.pending.push_back(nonce.clone());
        while self.pending.len() > 32 {
            self.pending.pop_front();
        }
        let mut wire_activity = json!(activity);
        // The dashboard uses camelCase. Discord RPC requires snake_case in assets.
        if let Some(assets) = activity.and_then(|activity| activity.assets.as_ref()) {
            wire_activity["assets"] = Value::Object(
                [
                    ("large_image", &assets.large_image),
                    ("large_text", &assets.large_text),
                    ("small_image", &assets.small_image),
                    ("small_text", &assets.small_text),
                ]
                .into_iter()
                .filter_map(|(key, value)| {
                    value
                        .as_ref()
                        .map(|text| (key.into(), Value::String(text.clone())))
                })
                .collect(),
            );
        }
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "nonce": nonce,
            "args": {
                "pid": pid,
                "activity": wire_activity,
            },
        });
        let frame = encode_frame(OP_FRAME, &payload).map_err(|_| SessionError::Encode)?;
        Ok((nonce, frame))
    }

    pub fn handle_frame(&mut self, opcode: u32, payload: &Value) -> Vec<SessionEvent> {
        let mut events = Vec::new();
        match opcode {
            OP_PING => {
                events.push(SessionEvent::Pong(payload.clone()));
            }
            OP_PONG => {}
            OP_CLOSE => {
                self.state = SessionState::Closed;
                events.push(SessionEvent::Closed {
                    code: payload.get("code").and_then(Value::as_i64).or_else(|| {
                        payload
                            .get("data")
                            .and_then(|d| d.get("code"))
                            .and_then(Value::as_i64)
                    }),
                    message: safe_message(payload),
                });
            }
            OP_FRAME => {
                let event = payload.get("evt").and_then(Value::as_str);
                if matches!(event, Some("READY")) {
                    if self.state == SessionState::AwaitingReady {
                        self.state = SessionState::Ready;
                        events.push(SessionEvent::Ready);
                    }
                } else if matches!(event, Some("ERROR")) {
                    events.push(SessionEvent::RpcError {
                        code: error_code(payload),
                        message: safe_message(payload),
                    });
                } else if payload.get("cmd").and_then(Value::as_str) == Some("SET_ACTIVITY") {
                    let nonce = payload
                        .get("nonce")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    if !nonce.is_empty() {
                        self.pending.retain(|pending| pending != &nonce);
                    }
                    events.push(SessionEvent::ActivityAcknowledged { nonce });
                }
            }
            _ => {}
        }
        events
    }

    pub fn mark_closed(&mut self) {
        self.state = SessionState::Closed;
    }
}

fn error_code(payload: &Value) -> Option<i64> {
    payload
        .get("data")
        .and_then(|data| data.get("code"))
        .and_then(Value::as_i64)
        .or_else(|| payload.get("code").and_then(Value::as_i64))
}

fn safe_message(payload: &Value) -> String {
    let raw = payload
        .get("data")
        .and_then(|data| data.get("message"))
        .and_then(Value::as_str)
        .or_else(|| payload.get("message").and_then(Value::as_str))
        .unwrap_or("Discord closed the connection");
    redact_log_line(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::ActivityTimestamps;
    use crate::discord::framing::decode_frame;

    const APP_ID: &str = "123456789012345678";

    fn ready_session() -> RpcSession {
        let mut session = RpcSession::new(APP_ID, 1_000).unwrap();
        let events = session.handle_frame(
            OP_FRAME,
            &json!({"cmd":"DISPATCH","evt":"READY","data":{"v":1,"user":{"username":"ignored"}}}),
        );
        assert_eq!(events, vec![SessionEvent::Ready]);
        session
    }

    #[test]
    fn rejects_invalid_app_id() {
        assert_eq!(
            RpcSession::new("nope", 1_000).unwrap_err(),
            SessionError::InvalidAppId
        );
    }

    #[test]
    fn handshake_has_version_and_client_id() {
        let session = RpcSession::new(APP_ID, 1_000).unwrap();
        let frame = session.handshake_frame().unwrap();
        let (opcode, payload, _) = decode_frame(&frame).unwrap().unwrap();
        assert_eq!(opcode, OP_HANDSHAKE);
        assert_eq!(payload["v"], 1);
        assert_eq!(payload["client_id"], APP_ID);
    }

    #[test]
    fn ready_transitions_state() {
        let session = ready_session();
        assert!(session.is_ready());
    }

    #[test]
    fn activity_requires_ready() {
        let mut session = RpcSession::new(APP_ID, 1_000).unwrap();
        assert_eq!(
            session.activity_frame(42, None, 2_000).unwrap_err(),
            SessionError::NotReady
        );
    }

    #[test]
    fn set_activity_shape_is_correct() {
        let mut session = ready_session();
        let activity = Activity {
            name: Some("OpenCode".into()),
            details: Some("AI coding agent".into()),
            state: Some("Agent session".into()),
            timestamps: Some(ActivityTimestamps {
                start: Some(1_700_000_000),
                end: None,
            }),
            activity_type: Some(0),
            ..Default::default()
        };
        let (nonce, frame) = session
            .activity_frame(4242, Some(&activity), 1_800_000_000_000)
            .unwrap();
        let (opcode, payload, _) = decode_frame(&frame).unwrap().unwrap();
        assert_eq!(opcode, OP_FRAME);
        assert_eq!(payload["cmd"], "SET_ACTIVITY");
        assert_eq!(payload["nonce"], nonce);
        assert_eq!(payload["args"]["pid"], 4242);
        assert_eq!(payload["args"]["activity"]["name"], "OpenCode");
        assert_eq!(payload["args"]["activity"]["type"], 0);
        assert_eq!(payload["args"]["activity"]["details"], "AI coding agent");
        assert_eq!(
            payload["args"]["activity"]["timestamps"]["start"],
            1_700_000_000i64
        );
        assert!(payload["args"]["activity"].get("buttons").is_none());
    }

    #[test]
    fn clear_sends_null_activity() {
        let mut session = ready_session();
        let (_, frame) = session
            .activity_frame(4242, None, 1_800_000_000_000)
            .unwrap();
        let (_, payload, _) = decode_frame(&frame).unwrap().unwrap();
        assert!(payload["args"]["activity"].is_null());
    }

    #[test]
    fn nonces_are_unique() {
        let mut session = ready_session();
        let (a, _) = session.activity_frame(1, None, 2_000).unwrap();
        let (b, _) = session.activity_frame(1, None, 2_000).unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn ping_produces_pong_event() {
        let mut session = ready_session();
        let events = session.handle_frame(OP_PING, &json!({"hello":"world"}));
        assert_eq!(events, vec![SessionEvent::Pong(json!({"hello":"world"}))]);
    }

    #[test]
    fn activity_ack_is_reported() {
        let mut session = ready_session();
        let (nonce, _) = session.activity_frame(1, None, 2_000).unwrap();
        let events = session.handle_frame(
            OP_FRAME,
            &json!({"cmd":"SET_ACTIVITY","evt":null,"nonce":nonce,"data":null}),
        );
        assert!(matches!(
            events.as_slice(),
            [SessionEvent::ActivityAcknowledged { .. }]
        ));
    }

    #[test]
    fn discord_error_is_sanitized() {
        let mut session = ready_session();
        let events = session.handle_frame(
            OP_FRAME,
            &json!({"cmd":"SET_ACTIVITY","evt":"ERROR","data":{"code":4000,"message":"bad C:\\Users\\alice\\x"}}),
        );
        match &events[0] {
            SessionEvent::RpcError { code, message } => {
                assert_eq!(*code, Some(4000));
                assert!(!message.contains("alice"));
            }
            other => panic!("unexpected event {other:?}"),
        }
    }

    #[test]
    fn close_transitions_to_closed() {
        let mut session = ready_session();
        let events = session.handle_frame(OP_CLOSE, &json!({"code":1000,"message":"bye"}));
        assert!(matches!(events.as_slice(), [SessionEvent::Closed { .. }]));
        assert_eq!(session.state(), SessionState::Closed);
    }

    #[test]
    fn unknown_frames_are_ignored() {
        let mut session = ready_session();
        assert!(session
            .handle_frame(OP_FRAME, &json!({"cmd":"OTHER"}))
            .is_empty());
    }
}
