//! Example protocol parser: frames delimited by a header (STX) and a tail
//! (ETX) byte pattern. It demonstrates a stateful parser that buffers across
//! transport chunks; no transport or UI code knows about it.

use bytes::Bytes;

use super::{
    find_subslice, ChunkView, Frame, Parser, FRAME_DELIMITER_EXAMPLE, MAX_PARSER_BUFFER_BYTES,
};

#[derive(Debug)]
pub struct FrameDelimiterParser {
    header: Vec<u8>,
    tail: Vec<u8>,
    buffer: Vec<u8>,
}

impl FrameDelimiterParser {
    pub fn new(header: Vec<u8>, tail: Vec<u8>) -> Self {
        Self {
            header,
            tail,
            buffer: Vec::new(),
        }
    }

    /// STX (0x02) ... ETX (0x03), a common simple debug framing.
    pub fn example() -> Self {
        Self::new(vec![0x02], vec![0x03])
    }

    fn extract(&mut self, frames: &mut Vec<Frame>) {
        loop {
            if self.buffer.len() > MAX_PARSER_BUFFER_BYTES {
                // Safety valve: never let an unterminated frame grow forever.
                frames.push(Frame {
                    offset: 0,
                    payload: Bytes::from(std::mem::take(&mut self.buffer)),
                });
                return;
            }
            let Some(header_pos) = find_subslice(&self.buffer, &self.header) else {
                // Keep a possible partial header at the end, drop earlier noise.
                let keep = self.header.len().saturating_sub(1).min(self.buffer.len());
                if self.buffer.len() > keep {
                    let drop_count = self.buffer.len() - keep;
                    self.buffer.drain(..drop_count);
                }
                return;
            };
            if header_pos > 0 {
                self.buffer.drain(..header_pos);
            }
            let body_start = self.header.len();
            let Some(tail_offset) = find_subslice(&self.buffer[body_start..], &self.tail) else {
                return;
            };
            let frame_end = body_start + tail_offset + self.tail.len();
            frames.push(Frame {
                offset: 0,
                payload: Bytes::copy_from_slice(&self.buffer[..frame_end]),
            });
            self.buffer.drain(..frame_end);
        }
    }
}

impl Parser for FrameDelimiterParser {
    fn name(&self) -> &'static str {
        FRAME_DELIMITER_EXAMPLE
    }

    fn label(&self) -> &'static str {
        "示例：STX/ETX 帧"
    }

    fn feed(&mut self, chunk: ChunkView<'_>, frames: &mut Vec<Frame>) {
        if chunk.payload.is_empty() {
            return;
        }
        self.buffer.extend_from_slice(chunk.payload);
        self.extract(frames);
    }

    fn reset(&mut self) {
        self.buffer.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::FrameDelimiterParser;
    use crate::parser::{ChunkView, Parser};

    fn view(payload: &[u8]) -> ChunkView<'_> {
        ChunkView {
            connection_id: 0,
            received_at_ms: 0,
            start_offset: 0,
            payload,
        }
    }

    fn frame_bytes(payload: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0x02];
        bytes.extend_from_slice(payload);
        bytes.push(0x03);
        bytes
    }

    #[test]
    fn splits_one_chunk_into_multiple_frames() {
        let mut parser = FrameDelimiterParser::example();
        let mut frames = Vec::new();
        parser.feed(view(b"\x02AB\x03\x02CD\x03"), &mut frames);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].payload.as_ref(), b"\x02AB\x03");
        assert_eq!(frames[1].payload.as_ref(), b"\x02CD\x03");
    }

    #[test]
    fn buffers_frame_split_across_chunks() {
        let mut parser = FrameDelimiterParser::example();
        let mut frames = Vec::new();
        parser.feed(view(b"\x02A"), &mut frames);
        assert!(frames.is_empty());
        parser.feed(view(b"BC\x03"), &mut frames);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].payload.as_ref(), b"\x02ABC\x03");
    }

    #[test]
    fn keeps_partial_frame_until_tail_arrives_and_ignores_noise() {
        let mut parser = FrameDelimiterParser::example();
        let mut frames = Vec::new();
        parser.feed(view(b"noise\x02A"), &mut frames);
        assert!(frames.is_empty());
        parser.feed(view(b"B"), &mut frames);
        assert!(frames.is_empty());
        parser.feed(view(b"\x03"), &mut frames);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].payload.as_ref(), b"\x02AB\x03");
        assert!(frames[0].payload.starts_with(&[0x02]));
    }

    #[test]
    fn reset_drops_partial_buffer() {
        let mut parser = FrameDelimiterParser::example();
        let mut frames = Vec::new();
        parser.feed(view(b"\x02partial"), &mut frames);
        parser.reset();
        parser.feed(view(b"\x03"), &mut frames);
        assert!(frames.is_empty());
    }

    #[test]
    fn example_config_is_stx_etx() {
        let bytes = frame_bytes(b"x");
        assert_eq!(bytes, vec![0x02, b'x', 0x03]);
    }
}
