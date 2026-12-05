//! Display formatting and send-side encoding (ASCII / UTF-8 / HEX).

use std::fmt::Write as _;

use bytes::Bytes;

use crate::constants::{HEX_BYTES_PER_LINE, HEX_OFFSET_WIDTH};
use crate::error::{AppError, ErrorCode};
use crate::types::{DisplayFormat, LineEnding};

/// Formats one received chunk for the UI and traffic log.
pub fn format_bytes(
    format: DisplayFormat,
    bytes: &[u8],
    start_offset: u64,
    show_offset: bool,
) -> String {
    match format {
        DisplayFormat::Hex => format_hex(bytes, start_offset, show_offset),
        DisplayFormat::Ascii => format_ascii(bytes),
        DisplayFormat::Utf8 => format_utf8(bytes),
    }
}

/// Converts the composer content to the bytes placed on the wire.
pub fn encode_send(
    format: DisplayFormat,
    content: &str,
    line_ending: LineEnding,
) -> Result<Bytes, AppError> {
    let mut payload = match format {
        DisplayFormat::Ascii => encode_ascii(content)?,
        DisplayFormat::Utf8 => content.as_bytes().to_vec(),
        DisplayFormat::Hex => encode_hex(content)?,
    };
    payload.extend_from_slice(line_ending.bytes());
    Ok(Bytes::from(payload))
}

fn format_hex(bytes: &[u8], start_offset: u64, show_offset: bool) -> String {
    let mut output = String::with_capacity(bytes.len().saturating_mul(3));
    if !show_offset {
        // 不开偏移时不插入换行：整段连续输出，由界面按面板宽度折行。
        // 界面和日志取的是同一份文本，日志里因此也是连续的一行。
        for (index, byte) in bytes.iter().enumerate() {
            if index > 0 {
                output.push(' ');
            }
            let _ = write!(output, "{byte:02X}");
        }
        return output;
    }
    for (line_index, chunk) in bytes.chunks(HEX_BYTES_PER_LINE).enumerate() {
        if line_index > 0 {
            output.push('\n');
        }
        let offset = start_offset + (line_index * HEX_BYTES_PER_LINE) as u64;
        let _ = write!(output, "{offset:0width$X}  ", width = HEX_OFFSET_WIDTH);
        for (index, byte) in chunk.iter().enumerate() {
            if index > 0 {
                output.push(' ');
            }
            let _ = write!(output, "{byte:02X}");
        }
    }
    output
}

fn format_ascii(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        match byte {
            b'\r' => {
                let next_is_lf = bytes.get(index + 1) == Some(&b'\n');
                if !next_is_lf {
                    output.push('\n');
                }
            }
            b'\n' => output.push('\n'),
            _ if is_printable_ascii(byte) => output.push(char::from(byte)),
            _ => output.push('.'),
        }
        index += 1;
    }
    output
}

fn format_utf8(bytes: &[u8]) -> String {
    let decoded = String::from_utf8_lossy(bytes);
    let mut output = String::with_capacity(decoded.len());
    for character in decoded.chars() {
        match character {
            '\u{FFFD}' => output.push('.'),
            '\n' | '\r' | '\t' => output.push(character),
            value if value.is_control() => output.push('.'),
            value => output.push(value),
        }
    }
    output
}

fn encode_ascii(content: &str) -> Result<Vec<u8>, AppError> {
    let mut output = Vec::with_capacity(content.len());
    for character in content.chars() {
        if (character as u32) > 0x7F {
            return Err(AppError::new(
                ErrorCode::InvalidConfig,
                "ASCII 模式只接受 0x00–0x7F 字符",
            ));
        }
        output.push(character as u8);
    }
    Ok(output)
}

fn encode_hex(content: &str) -> Result<Vec<u8>, AppError> {
    let compact: String = content
        .chars()
        .filter(|value| !value.is_whitespace())
        .collect();
    if compact.len() % 2 != 0 {
        return Err(AppError::new(
            ErrorCode::InvalidHex,
            "HEX 输入必须是偶数个字符",
        ));
    }
    if !compact.is_ascii() || !compact.bytes().all(|value| value.is_ascii_hexdigit()) {
        return Err(AppError::new(ErrorCode::InvalidHex, "HEX 输入包含非法字符"));
    }
    let mut output = Vec::with_capacity(compact.len() / 2);
    for chunk in compact.as_bytes().chunks(2) {
        let pair = std::str::from_utf8(chunk)
            .map_err(|_| AppError::new(ErrorCode::InvalidHex, "HEX 输入编码非法"))?;
        let value = u8::from_str_radix(pair, 16)
            .map_err(|_| AppError::new(ErrorCode::InvalidHex, "HEX 字节解析失败"))?;
        output.push(value);
    }
    Ok(output)
}

fn is_printable_ascii(byte: u8) -> bool {
    (0x20..=0x7E).contains(&byte)
}

#[cfg(test)]
mod tests {
    use super::{encode_send, format_bytes};
    use crate::types::{DisplayFormat, LineEnding};

    #[test]
    fn hex_with_offset_has_no_ascii_gutter() {
        let text = format_bytes(DisplayFormat::Hex, &[0x41, 0x00], 0x10, true);
        assert_eq!(text, "00000010  41 00");
        assert!(!text.contains('|'));
    }

    #[test]
    fn hex_without_offset_is_space_separated_uppercase() {
        let text = format_bytes(DisplayFormat::Hex, &[0x41, 0x0a, 0xff], 0, false);
        assert_eq!(text, "41 0A FF");
        assert!(!text.contains("00000000"));
    }

    #[test]
    fn long_hex_without_offset_stays_on_one_line() {
        let text = format_bytes(DisplayFormat::Hex, &[0; 18], 0, false);
        assert_eq!(text.split('\n').count(), 1);
        assert_eq!(text.split(' ').count(), 18);
        assert!(!text.ends_with(' '));
    }

    #[test]
    fn ascii_replaces_controls() {
        let text = format_bytes(DisplayFormat::Ascii, &[b'A', 0x00, b'\n', b'B'], 0, false);
        assert_eq!(text, "A.\nB");
    }

    #[test]
    fn utf8_keeps_multibyte_and_replaces_invalid() {
        let text = format_bytes(DisplayFormat::Utf8, "中".as_bytes(), 0, false);
        assert_eq!(text, "中");
        let invalid = format_bytes(DisplayFormat::Utf8, &[0xFF], 0, false);
        assert_eq!(invalid, ".");
    }

    #[test]
    fn send_hex_appends_line_ending() {
        let bytes = encode_send(DisplayFormat::Hex, "41 42", LineEnding::Crlf).unwrap_or_default();
        assert_eq!(&bytes[..], b"AB\r\n");
    }

    #[test]
    fn send_hex_rejects_odd_length() {
        assert!(encode_send(DisplayFormat::Hex, "A", LineEnding::None).is_err());
    }

    #[test]
    fn send_ascii_rejects_non_ascii() {
        assert!(encode_send(DisplayFormat::Ascii, "中", LineEnding::None).is_err());
    }
}
