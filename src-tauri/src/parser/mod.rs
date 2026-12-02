//! Pluggable receive-side parsing pipeline.
//!
//! Transport tasks emit raw byte chunks; a [`Parser`] turns a chunk stream into
//! display frames. Adding a protocol parser only requires implementing the
//! trait and registering it in [`available_parsers`] / [`build_parser`]; the
//! transport layer, manager routing, UI components and IPC frame format stay
//! untouched.

pub mod frame_delimiter;
pub mod pass_through;

use bytes::Bytes;
use serde::Serialize;

use crate::error::{AppError, ErrorCode};

pub use frame_delimiter::FrameDelimiterParser;
pub use pass_through::PassThroughParser;

pub const PASS_THROUGH: &str = "passThrough";
pub const FRAME_DELIMITER_EXAMPLE: &str = "frameDelimiterExample";
pub const DEFAULT_PARSER: &str = PASS_THROUGH;

/// Upper bound for a parser's internal cross-chunk buffer.
pub const MAX_PARSER_BUFFER_BYTES: usize = 1024 * 1024;

/// Raw chunk handed to a parser. The payload borrows the transport buffer until
/// the parser returns, so parsers must copy anything they keep. Metadata fields
/// are available for protocol parsers that need timing/offset/connection
/// context.
#[allow(dead_code)]
pub struct ChunkView<'a> {
    pub connection_id: u32,
    pub received_at_ms: u64,
    pub start_offset: u64,
    pub payload: &'a [u8],
}

/// One display frame produced by a parser. `offset` is relative to the start of
/// the chunk that triggered the frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub offset: u64,
    pub payload: Bytes,
}

pub trait Parser: Send {
    /// Stable identifier used by the IPC/parser selection.
    fn name(&self) -> &'static str;
    /// Human-readable label for the UI selector.
    fn label(&self) -> &'static str;
    fn feed(&mut self, chunk: ChunkView<'_>, frames: &mut Vec<Frame>);
    fn reset(&mut self);
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ParserInfo {
    pub name: String,
    pub label: String,
}

/// Registry of parsers exposed to the UI. Adding a parser means implementing
/// [`Parser`] and adding its name to this list; the generic UI selector picks it
/// up automatically.
pub fn available_parsers() -> Vec<ParserInfo> {
    [PASS_THROUGH, FRAME_DELIMITER_EXAMPLE]
        .iter()
        .filter_map(|name| build_parser(name).ok())
        .map(|parser| ParserInfo {
            name: parser.name().to_string(),
            label: parser.label().to_string(),
        })
        .collect()
}

pub fn build_parser(name: &str) -> Result<Box<dyn Parser>, AppError> {
    match name {
        PASS_THROUGH => Ok(Box::new(PassThroughParser::new())),
        FRAME_DELIMITER_EXAMPLE => Ok(Box::new(FrameDelimiterParser::example())),
        other => Err(AppError::new(
            ErrorCode::ParserError,
            format!("未知解析器: {other}"),
        )),
    }
}

pub fn default_parser() -> Box<dyn Parser> {
    Box::new(PassThroughParser::new())
}

pub(crate) fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::{available_parsers, build_parser, PASS_THROUGH};

    #[test]
    fn registry_lists_and_builds_every_parser() {
        let parsers = available_parsers();
        assert!(parsers.iter().any(|info| info.name == PASS_THROUGH));
        for info in parsers {
            let parser = build_parser(&info.name).expect("registered parser builds");
            assert_eq!(parser.name(), info.name);
            assert!(!parser.label().is_empty());
        }
    }

    #[test]
    fn unknown_parser_is_rejected() {
        assert!(build_parser("doesNotExist").is_err());
    }

    #[test]
    fn find_subslice_matches_header_pattern() {
        assert_eq!(super::find_subslice(b"xx\x02AB\x03", &[0x02]), Some(2));
        assert_eq!(super::find_subslice(b"abc", &[0x02, 0x03]), None);
    }
}
