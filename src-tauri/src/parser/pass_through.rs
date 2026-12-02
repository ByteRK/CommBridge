//! Default parser: every transport chunk becomes exactly one display frame.

use bytes::Bytes;

use super::{ChunkView, Frame, Parser, PASS_THROUGH};

#[derive(Debug, Default)]
pub struct PassThroughParser;

impl PassThroughParser {
    pub fn new() -> Self {
        Self
    }
}

impl Parser for PassThroughParser {
    fn name(&self) -> &'static str {
        PASS_THROUGH
    }

    fn label(&self) -> &'static str {
        "透传（默认）"
    }

    fn feed(&mut self, chunk: ChunkView<'_>, frames: &mut Vec<Frame>) {
        if chunk.payload.is_empty() {
            return;
        }
        frames.push(Frame {
            offset: 0,
            payload: Bytes::copy_from_slice(chunk.payload),
        });
    }

    fn reset(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::PassThroughParser;
    use crate::parser::{ChunkView, Parser};

    fn view(payload: &[u8]) -> ChunkView<'_> {
        ChunkView {
            connection_id: 0,
            received_at_ms: 0,
            start_offset: 0,
            payload,
        }
    }

    #[test]
    fn emits_one_frame_per_chunk() {
        let mut parser = PassThroughParser::new();
        let mut frames = Vec::new();
        parser.feed(view(b"abc"), &mut frames);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].payload.as_ref(), b"abc");
        parser.feed(view(b""), &mut frames);
        assert_eq!(frames.len(), 1);
    }
}
