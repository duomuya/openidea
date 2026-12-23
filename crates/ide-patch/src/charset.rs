//! Text encoding detection, decoding and encoding (the IntelliJ plugin's `TextCharset`).
//!
//! NCC files mix UTF-8 / UTF-16 (with or without BOM) / GBK in one directory, so files are
//! probed in this order: BOM, XML declaration, BOM-less UTF-16 zero-byte pattern, strict
//! UTF-8, then the fallback (GBK unless the caller names another one).

use encoding_rs::GBK;
use std::io;
use std::path::Path;

/// An encoding a probe can return.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16Le,
    Utf16Be,
    Gbk,
    Latin1,
    /// A named encoding from an XML declaration that is not supported for decoding.
    Other(String),
}

impl Encoding {
    /// Java `Charset.name()`-style label.
    pub fn name(&self) -> String {
        match self {
            Encoding::Utf8 => "UTF-8".to_owned(),
            Encoding::Utf16Le => "UTF-16LE".to_owned(),
            Encoding::Utf16Be => "UTF-16BE".to_owned(),
            Encoding::Gbk => "GBK".to_owned(),
            Encoding::Latin1 => "ISO-8859-1".to_owned(),
            Encoding::Other(name) => name.clone(),
        }
    }
}

/// Encoding for a name from an XML declaration (case-insensitive), `None` when unsupported.
fn for_name(name: &str) -> Option<Encoding> {
    let lower = name.trim().to_ascii_lowercase();
    match lower.as_str() {
        "utf-8" | "utf8" => Some(Encoding::Utf8),
        "utf-16le" => Some(Encoding::Utf16Le),
        "utf-16be" => Some(Encoding::Utf16Be),
        "utf-16" => Some(Encoding::Utf16Be),
        "gbk" | "gb2312" | "gb18030" | "x-gbk" => Some(Encoding::Gbk),
        "iso-8859-1" | "latin1" | "iso8859-1" => Some(Encoding::Latin1),
        _ => None,
    }
}

fn bom_encoding(data: &[u8]) -> Option<Encoding> {
    if data.len() >= 3 && data[0] == 0xEF && data[1] == 0xBB && data[2] == 0xBF {
        return Some(Encoding::Utf8);
    }
    if data.len() >= 2 && data[0] == 0xFF && data[1] == 0xFE {
        return Some(Encoding::Utf16Le);
    }
    if data.len() >= 2 && data[0] == 0xFE && data[1] == 0xFF {
        return Some(Encoding::Utf16Be);
    }
    None
}

/// The first `encoding="..."` / `encoding='...'` attribute in the first 1024 bytes.
fn declared_encoding(data: &[u8]) -> Option<String> {
    let limit = data.len().min(1024);
    // Latin-1 view: every byte is one char.
    let head: String = data[..limit].iter().map(|&b| b as char).collect();
    let bytes = head.as_bytes();
    let mut i = 0;
    while i + 8 <= bytes.len() {
        if &bytes[i..i + 8] == b"encoding" {
            let mut j = i + 8;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'=' {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let quote = bytes[j];
                    j += 1;
                    let start = j;
                    while j < bytes.len()
                        && (bytes[j].is_ascii_alphanumeric()
                            || bytes[j] == b'_'
                            || bytes[j] == b'.'
                            || bytes[j] == b'-')
                    {
                        j += 1;
                    }
                    if j < bytes.len() && bytes[j] == quote && j > start {
                        return Some(head[start..j].to_owned());
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// BOM-less UTF-16 detection by the position of zero bytes (ASCII text in UTF-16 has every
/// other byte zero).
fn utf16_without_bom(data: &[u8]) -> Option<Encoding> {
    let limit = data.len().min(4096);
    let mut even_zero = 0usize;
    let mut odd_zero = 0usize;
    let mut even_count = 0usize;
    let mut odd_count = 0usize;
    for (i, &b) in data[..limit].iter().enumerate() {
        if i & 1 == 0 {
            even_count += 1;
            if b == 0 {
                even_zero += 1;
            }
        } else {
            odd_count += 1;
            if b == 0 {
                odd_zero += 1;
            }
        }
    }
    if even_count == 0 || odd_count == 0 {
        return None;
    }
    if odd_zero == odd_count {
        return Some(Encoding::Utf16Le);
    }
    if even_zero == even_count {
        return Some(Encoding::Utf16Be);
    }
    if odd_zero * 4 > limit && odd_zero > even_zero {
        return Some(Encoding::Utf16Le);
    }
    if even_zero * 4 > limit && even_zero > odd_zero {
        return Some(Encoding::Utf16Be);
    }
    None
}

/// Detects the encoding of `data`, as the plugin's `TextCharset.detect(data, fallbackHint)`.
pub fn detect(data: &[u8], fallback: Option<Encoding>) -> Encoding {
    if data.is_empty() {
        return fallback.unwrap_or(Encoding::Utf8);
    }
    if let Some(enc) = bom_encoding(data) {
        return enc;
    }
    if let Some(name) = declared_encoding(data)
        && let Some(enc) = for_name(&name)
    {
        return enc;
    }
    if let Some(enc) = utf16_without_bom(data) {
        return enc;
    }
    if std::str::from_utf8(data).is_ok() {
        return Encoding::Utf8;
    }
    fallback.unwrap_or(Encoding::Gbk)
}

fn decode_utf16(data: &[u8], little_endian: bool) -> String {
    let units: Vec<u16> = data
        .chunks_exact(2)
        .map(|pair| {
            if little_endian { u16::from_le_bytes([pair[0], pair[1]]) } else { u16::from_be_bytes([pair[0], pair[1]]) }
        })
        .collect();
    char::decode_utf16(units).map(|c| c.unwrap_or('\u{FFFD}')).collect()
}

/// Decodes `data` with `encoding`; a leading BOM is removed.
pub fn decode_with(data: &[u8], encoding: &Encoding) -> String {
    match encoding {
        Encoding::Utf8 => {
            let body = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(data);
            String::from_utf8_lossy(body).into_owned()
        }
        Encoding::Utf16Le => {
            let body = data.strip_prefix(&[0xFF, 0xFE]).unwrap_or(data);
            decode_utf16(body, true)
        }
        Encoding::Utf16Be => {
            let body = data.strip_prefix(&[0xFE, 0xFF]).unwrap_or(data);
            decode_utf16(body, false)
        }
        Encoding::Gbk => GBK.decode(data).0.into_owned(),
        Encoding::Latin1 => data.iter().map(|&b| b as char).collect(),
        Encoding::Other(_) => String::from_utf8_lossy(data).into_owned(),
    }
}

/// Detects and decodes `data` (the plugin's `TextCharset.decode(data, fallbackHint)`).
pub fn decode(data: &[u8], fallback: Option<Encoding>) -> String {
    if data.is_empty() {
        return String::new();
    }
    let encoding = detect(data, fallback);
    decode_with(data, &encoding)
}

/// Whether `data` starts with a UTF-8 / UTF-16 BOM.
pub fn has_bom(data: &[u8]) -> bool {
    bom_encoding(data).is_some()
}

/// The BOM bytes for `encoding` (empty when it has none).
pub fn bom_bytes(encoding: &Encoding) -> &'static [u8] {
    match encoding {
        Encoding::Utf8 => &[0xEF, 0xBB, 0xBF],
        Encoding::Utf16Le => &[0xFF, 0xFE],
        Encoding::Utf16Be => &[0xFE, 0xFF],
        _ => &[],
    }
}

/// Encodes `text` in `encoding`, with a leading BOM when `with_bom`.
pub fn encode(text: &str, encoding: &Encoding, with_bom: bool) -> Vec<u8> {
    let body: Vec<u8> = match encoding {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf16Le => text.encode_utf16().flat_map(|u| u.to_le_bytes()).collect(),
        Encoding::Utf16Be => text.encode_utf16().flat_map(|u| u.to_be_bytes()).collect(),
        Encoding::Gbk => GBK.encode(text).0.into_owned(),
        Encoding::Latin1 => text.chars().map(|c| if (c as u32) <= 0xFF { c as u8 } else { b'?' }).collect(),
        Encoding::Other(_) => text.as_bytes().to_vec(),
    };
    if with_bom {
        let mut out = bom_bytes(encoding).to_vec();
        out.extend_from_slice(&body);
        out
    } else {
        body
    }
}

/// Writes `content` to `file` in `encoding`, creating parent directories, optionally with BOM.
pub fn write(file: &Path, content: &str, encoding: &Encoding, with_bom: bool) -> io::Result<()> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(file, encode(content, encoding, with_bom))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_boms() {
        assert_eq!(detect(&[0xEF, 0xBB, 0xBF, b'a'], None), Encoding::Utf8);
        assert_eq!(detect(&[0xFF, 0xFE, b'a', 0], None), Encoding::Utf16Le);
        assert_eq!(detect(&[0xFE, 0xFF, 0, b'a'], None), Encoding::Utf16Be);
        assert!(has_bom(&[0xEF, 0xBB, 0xBF]));
        assert!(!has_bom(b"abc"));
    }

    #[test]
    fn detects_xml_declaration_and_gbk() {
        let xml = br#"<?xml version="1.0" encoding="GBK"?><a/>"#;
        assert_eq!(detect(xml, None), Encoding::Gbk);
        let decl = br#"<?xml version="1.0" encoding='UTF-16LE'?><a/>"#;
        assert_eq!(detect(decl, None), Encoding::Utf16Le);
        // GBK bytes for "中文" are not valid UTF-8.
        assert_eq!(detect(&[0xD6, 0xD0, 0xCE, 0xC4], None), Encoding::Gbk);
        assert_eq!(decode(&[0xD6, 0xD0, 0xCE, 0xC4], None), "中文");
    }

    #[test]
    fn detects_bomless_utf16_by_zero_bytes() {
        let text: Vec<u8> = "key=value\n".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        assert_eq!(detect(&text, None), Encoding::Utf16Le);
        assert_eq!(decode(&text, None), "key=value\n");
        let text_be: Vec<u8> = "key=value\n".encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        assert_eq!(detect(&text_be, None), Encoding::Utf16Be);
        assert_eq!(decode(&text_be, None), "key=value\n");
    }

    #[test]
    fn round_trips_each_encoding_preserving_bom() {
        let text = "键=值\nhello";
        for (enc, bom) in [
            (Encoding::Utf8, true),
            (Encoding::Utf8, false),
            (Encoding::Utf16Le, true),
            (Encoding::Utf16Be, true),
            (Encoding::Gbk, false),
        ] {
            let bytes = encode(text, &enc, bom);
            assert_eq!(has_bom(&bytes), bom);
            assert_eq!(detect(&bytes, None), if enc == Encoding::Utf8 { Encoding::Utf8 } else { enc.clone() });
            assert_eq!(decode(&bytes, None), text, "{enc:?} bom={bom}");
        }
    }
}
