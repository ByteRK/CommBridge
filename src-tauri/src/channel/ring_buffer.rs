//! Byte-capped ring of received chunks. The oldest whole chunk is dropped when
//! the next chunk would exceed the configured payload-byte limit.

use std::collections::VecDeque;

use bytes::Bytes;

use crate::types::{ConnectionId, Direction};

#[derive(Debug, Clone)]
pub struct BufferedChunk {
    /// Globally ordered display sequence; unique across primary and forward.
    pub display_seq: u64,
    pub start_offset: u64,
    pub received_at_ms: u64,
    pub direction: Direction,
    pub connection_id: ConnectionId,
    /// Forwarding annotation captured when the chunk arrived; replayed as-is so
    /// "written to serial" / "display only" stays accurate after a replay.
    pub flags: u16,
    pub payload: Bytes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DropNotice {
    /// Display sequence of the oldest retained chunk; the UI drops everything
    /// below it.
    pub oldest_display_seq: u64,
    pub dropped_chunks: u64,
    pub dropped_bytes: u64,
}

#[derive(Debug)]
pub struct ChunkRing {
    max_bytes: usize,
    total_bytes: usize,
    chunks: VecDeque<BufferedChunk>,
}

impl ChunkRing {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            total_bytes: 0,
            chunks: VecDeque::new(),
        }
    }

    pub fn push(&mut self, chunk: BufferedChunk) -> Option<DropNotice> {
        self.total_bytes = self.total_bytes.saturating_add(chunk.payload.len());
        self.chunks.push_back(chunk);
        self.trim()
    }

    /// Applies a new byte cap, dropping the oldest whole chunks when the
    /// existing data no longer fits.
    pub fn set_max_bytes(&mut self, max_bytes: usize) -> Option<DropNotice> {
        self.max_bytes = max_bytes;
        self.trim()
    }

    fn trim(&mut self) -> Option<DropNotice> {
        let mut dropped_chunks = 0_u64;
        let mut dropped_bytes = 0_u64;
        while self.total_bytes > self.max_bytes && self.chunks.len() > 1 {
            if let Some(removed) = self.chunks.pop_front() {
                dropped_chunks += 1;
                dropped_bytes += removed.payload.len() as u64;
                self.total_bytes = self.total_bytes.saturating_sub(removed.payload.len());
            }
        }

        if dropped_chunks == 0 {
            return None;
        }
        Some(DropNotice {
            oldest_display_seq: self
                .chunks
                .front()
                .map_or(0, |chunk| chunk.display_seq),
            dropped_chunks,
            dropped_bytes,
        })
    }

    pub fn clear(&mut self) {
        self.chunks.clear();
        self.total_bytes = 0;
    }

    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Moves all chunks out (used by replay when re-rendering the buffer).
    pub fn take_chunks(&mut self) -> Vec<BufferedChunk> {
        self.total_bytes = 0;
        self.chunks.drain(..).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{BufferedChunk, ChunkRing};
    use crate::types::Direction;
    use bytes::Bytes;

    fn chunk(display_seq: u64, bytes: usize) -> BufferedChunk {
        BufferedChunk {
            display_seq,
            start_offset: 0,
            received_at_ms: 0,
            direction: Direction::Rx,
            connection_id: 0,
            flags: 0,
            payload: Bytes::from(vec![0_u8; bytes]),
        }
    }

    #[test]
    fn drops_oldest_whole_chunk() {
        let mut ring = ChunkRing::new(10);
        assert!(ring.push(chunk(1, 4)).is_none());
        assert!(ring.push(chunk(2, 4)).is_none());
        let notice = ring.push(chunk(3, 4)).expect("overflow should drop");
        assert_eq!(notice.dropped_chunks, 1);
        assert_eq!(notice.dropped_bytes, 4);
        assert_eq!(notice.oldest_display_seq, 2);
        assert_eq!(ring.total_bytes(), 8);
    }

    #[test]
    fn clear_resets_bytes() {
        let mut ring = ChunkRing::new(10);
        ring.push(chunk(1, 4));
        ring.clear();
        assert_eq!(ring.total_bytes(), 0);
    }

    #[test]
    fn lowering_limit_drops_oldest() {
        let mut ring = ChunkRing::new(100);
        ring.push(chunk(1, 8));
        ring.push(chunk(2, 8));
        ring.push(chunk(3, 8));
        let notice = ring.set_max_bytes(10).expect("limit change drops");
        assert_eq!(notice.oldest_display_seq, 3);
        assert_eq!(ring.total_bytes(), 8);
        assert_eq!(ring.max_bytes(), 10);
    }
}
