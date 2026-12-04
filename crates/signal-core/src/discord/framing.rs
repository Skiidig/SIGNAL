//! Discord local IPC framing: 4-byte little-endian opcode, 4-byte little-endian
//! payload length, UTF-8 JSON body. No external IPC crate is required.

use serde_json::Value;

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;
pub const OP_PING: u32 = 3;
pub const OP_PONG: u32 = 4;

pub const MAX_FRAME_BYTES: usize = 64 * 1024;
const HEADER_BYTES: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameError {
    PayloadTooLarge(usize),
    Incomplete,
    InvalidUtf8,
    InvalidJson,
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FrameError::PayloadTooLarge(size) => write!(f, "frame is too large: {size} bytes"),
            FrameError::Incomplete => write!(f, "frame is incomplete"),
            FrameError::InvalidUtf8 => write!(f, "frame is not valid UTF-8"),
            FrameError::InvalidJson => write!(f, "frame is not valid JSON"),
        }
    }
}

impl std::error::Error for FrameError {}

pub fn encode_frame(opcode: u32, payload: &Value) -> Result<Vec<u8>, FrameError> {
    let body = serde_json::to_vec(payload).map_err(|_| FrameError::InvalidJson)?;
    if body.len() > MAX_FRAME_BYTES {
        return Err(FrameError::PayloadTooLarge(body.len()));
    }
    let mut frame = Vec::with_capacity(HEADER_BYTES + body.len());
    frame.extend_from_slice(&opcode.to_le_bytes());
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(&body);
    Ok(frame)
}

/// Decode one frame from the front of `bytes`. Returns `None` when more data is
/// needed.
pub fn decode_frame(bytes: &[u8]) -> Result<Option<(u32, Value, usize)>, FrameError> {
    if bytes.len() < HEADER_BYTES {
        return Ok(None);
    }
    let opcode = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
    let length = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    if length > MAX_FRAME_BYTES {
        return Err(FrameError::PayloadTooLarge(length));
    }
    let end = HEADER_BYTES + length;
    if bytes.len() < end {
        return Ok(None);
    }
    let body = &bytes[HEADER_BYTES..end];
    let text = std::str::from_utf8(body).map_err(|_| FrameError::InvalidUtf8)?;
    let value: Value = serde_json::from_str(text).map_err(|_| FrameError::InvalidJson)?;
    Ok(Some((opcode, value, end)))
}

/// Incremental decoder for a named-pipe stream. Rejects oversized frames before
/// buffering unbounded data.
#[derive(Debug, Default)]
pub struct FrameDecoder {
    buffer: Vec<u8>,
}

impl FrameDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<(), FrameError> {
        self.buffer.extend_from_slice(bytes);
        if self.buffer.len() >= HEADER_BYTES {
            let length = u32::from_le_bytes(self.buffer[4..8].try_into().unwrap()) as usize;
            if length > MAX_FRAME_BYTES {
                self.buffer.clear();
                return Err(FrameError::PayloadTooLarge(length));
            }
        }
        if self.buffer.len() > MAX_FRAME_BYTES + HEADER_BYTES {
            self.buffer.clear();
            return Err(FrameError::PayloadTooLarge(self.buffer.len()));
        }
        Ok(())
    }

    pub fn next_frame(&mut self) -> Result<Option<(u32, Value)>, FrameError> {
        match decode_frame(&self.buffer) {
            Ok(Some((opcode, value, consumed))) => {
                self.buffer.drain(..consumed);
                Ok(Some((opcode, value)))
            }
            Ok(None) => Ok(None),
            Err(err) => {
                self.buffer.clear();
                Err(err)
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn round_trips_a_frame() {
        let payload = json!({"v": 1, "client_id": "123456789012345678"});
        let encoded = encode_frame(OP_HANDSHAKE, &payload).unwrap();
        let (opcode, decoded, consumed) = decode_frame(&encoded).unwrap().unwrap();
        assert_eq!(opcode, OP_HANDSHAKE);
        assert_eq!(decoded, payload);
        assert_eq!(consumed, encoded.len());
    }

    #[test]
    fn waits_for_complete_header_and_body() {
        let encoded = encode_frame(OP_FRAME, &json!({"ok": true})).unwrap();
        assert!(decode_frame(&encoded[..3]).unwrap().is_none());
        assert!(decode_frame(&encoded[..encoded.len() - 1])
            .unwrap()
            .is_none());
        assert!(decode_frame(&encoded).unwrap().is_some());
    }

    #[test]
    fn incremental_decoder_handles_split_and_multiple_frames() {
        let a = encode_frame(OP_FRAME, &json!({"n": 1})).unwrap();
        let b = encode_frame(OP_PING, &json!({"n": 2})).unwrap();
        let mut decoder = FrameDecoder::new();
        decoder.push(&a[..5]).unwrap();
        assert!(decoder.next_frame().unwrap().is_none());
        decoder.push(&a[5..]).unwrap();
        decoder.push(&b).unwrap();
        let (op1, val1) = decoder.next_frame().unwrap().unwrap();
        let (op2, val2) = decoder.next_frame().unwrap().unwrap();
        assert_eq!(op1, OP_FRAME);
        assert_eq!(val1["n"], 1);
        assert_eq!(op2, OP_PING);
        assert_eq!(val2["n"], 2);
        assert!(decoder.next_frame().unwrap().is_none());
    }

    #[test]
    fn rejects_oversized_declared_length() {
        let mut bytes = vec![0u8; 8];
        bytes[0..4].copy_from_slice(&OP_FRAME.to_le_bytes());
        bytes[4..8].copy_from_slice(&((MAX_FRAME_BYTES as u32) + 1).to_le_bytes());
        assert_eq!(
            decode_frame(&bytes),
            Err(FrameError::PayloadTooLarge(MAX_FRAME_BYTES + 1))
        );
        let mut decoder = FrameDecoder::new();
        assert!(decoder.push(&bytes).is_err());
        assert!(decoder.is_empty());
    }

    #[test]
    fn rejects_invalid_json() {
        let body = b"not json";
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&OP_FRAME.to_le_bytes());
        bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
        bytes.extend_from_slice(body);
        assert_eq!(decode_frame(&bytes), Err(FrameError::InvalidJson));
    }

    #[test]
    fn rejects_invalid_utf8() {
        let body = [0xff, 0xfe];
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&OP_FRAME.to_le_bytes());
        bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&body);
        assert_eq!(decode_frame(&bytes), Err(FrameError::InvalidUtf8));
    }

    #[test]
    fn handles_unicode_payload_length() {
        let encoded = encode_frame(OP_FRAME, &json!({"text": "café"})).unwrap();
        let (_, value, _) = decode_frame(&encoded).unwrap().unwrap();
        assert_eq!(value["text"], "café");
    }
}
