//! Smart paste of a Java class: reads Java source from the clipboard, finds its `package`
//! and class name, creates the package folders under the chosen directory and writes the file
//! (the IntelliJ plugin's `SmartPasteJavaClassAction`).

use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::{Path, PathBuf};

/// What happened when pasting into a directory.
#[derive(Clone, Debug, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SmartPasteOutcome {
    /// The file was written.
    Written { path: String },
    /// The target exists and `overwrite` was false; call again with `overwrite`.
    Exists { path: String },
    /// The text has no `package` declaration.
    NoPackage,
    /// No class / interface / enum name could be found in the text.
    NoClass,
}

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

/// Removes the header comment the IntelliJ decompiler puts on recreated sources.
pub fn strip_decompiler_header(source: &str) -> String {
    let headers = [
        "//\n// Source code recreated from a .class file by IntelliJ IDEA\n// (powered by Fernflower decompiler)\n//",
        "//\n// Source code recreated from a .class file by IntelliJ IDEA\n// (powered by Decompiler)\n//",
        "/*\n * Decompiled with CFR 0.152.\n */",
    ];
    let result = source.trim();
    for header in headers {
        if let Some(rest) = result.strip_prefix(header) {
            return rest.trim().to_owned();
        }
    }
    // Windows clipboards carry CRLF line endings.
    let normalized = result.replace("\r\n", "\n");
    for header in headers {
        if let Some(rest) = normalized.strip_prefix(header) {
            return rest.trim().to_owned();
        }
    }
    result.to_owned()
}

/// `package com.example.app;` anywhere at a line start (Java regex with MULTILINE).
pub fn parse_package(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut pos = 0;
    loop {
        let mut i = pos;
        while i < len && is_ws(bytes[i]) {
            i += 1;
        }
        if text[i..].starts_with("package") && i + 7 < len && is_ws(bytes[i + 7]) {
            let mut j = i + 7;
            while j < len && is_ws(bytes[j]) {
                j += 1;
            }
            if j < len && (bytes[j].is_ascii_alphabetic() || bytes[j] == b'_') {
                let start = j;
                j += 1;
                while j < len && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_' || bytes[j] == b'.') {
                    j += 1;
                }
                let name = text[start..j].to_owned();
                let mut k = j;
                while k < len && is_ws(bytes[k]) {
                    k += 1;
                }
                if k < len && bytes[k] == b';' {
                    return Some(name);
                }
            }
        }
        match text[pos..].find('\n') {
            Some(offset) => pos += offset + 1,
            None => return None,
        }
    }
}

fn skip_keyword_with_space(text: &str, at: usize, keyword: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    if !text[at..].starts_with(keyword) {
        return None;
    }
    let mut k = at + keyword.len();
    if k < bytes.len() && is_ws(bytes[k]) {
        while k < bytes.len() && is_ws(bytes[k]) {
            k += 1;
        }
        Some(k)
    } else {
        None
    }
}

fn class_name_at(text: &str, at: usize) -> Option<String> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut j = at;
    if let Some(k) = skip_keyword_with_space(text, j, "public") {
        j = k;
    }
    if let Some(k) = skip_keyword_with_space(text, j, "abstract") {
        j = k;
    }
    if let Some(k) = skip_keyword_with_space(text, j, "final") {
        j = k;
    }
    for keyword in ["class", "interface", "enum"] {
        if let Some(mut k) = skip_keyword_with_space(text, j, keyword) {
            if k < len && (bytes[k].is_ascii_alphabetic() || bytes[k] == b'_') {
                let start = k;
                k += 1;
                while k < len && (bytes[k].is_ascii_alphanumeric() || bytes[k] == b'_') {
                    k += 1;
                }
                return Some(text[start..k].to_owned());
            }
        }
    }
    None
}

/// The class / interface / enum name of the source (optional modifiers allowed).
pub fn extract_class_name(text: &str) -> Option<String> {
    let chars: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    for i in chars {
        if let Some(name) = class_name_at(text, i) {
            return Some(name);
        }
    }
    None
}

/// Target path for pasting `text` into `dir`, or why it cannot be placed.
pub fn target_path(dir: &Path, text: &str) -> Result<PathBuf, SmartPasteOutcome> {
    let cleaned = strip_decompiler_header(text);
    let Some(package) = parse_package(&cleaned) else {
        return Err(SmartPasteOutcome::NoPackage);
    };
    let Some(class_name) = extract_class_name(&cleaned) else {
        return Err(SmartPasteOutcome::NoClass);
    };
    let mut target_dir = dir.to_path_buf();
    for segment in package.split('.') {
        target_dir.push(segment);
    }
    Ok(target_dir.join(format!("{class_name}.java")))
}

/// Writes the clipboard source under `dir/<package>/<Class>.java` as UTF-8.
pub fn paste(dir: &Path, text: &str, overwrite: bool) -> Result<SmartPasteOutcome, String> {
    if !dir.is_dir() {
        return Err(format!("Directory does not exist: {}", dir.display()));
    }
    let cleaned = strip_decompiler_header(text);
    let target = match target_path(dir, text) {
        Ok(target) => target,
        Err(outcome) => return Ok(outcome),
    };
    if target.exists() && !overwrite {
        return Ok(SmartPasteOutcome::Exists { path: target.to_string_lossy().replace('\\', "/") });
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Unable to create directory: {e}"))?;
    }
    std::fs::write(&target, cleaned.as_bytes()).map_err(|e| format!("Unable to write file: {e}"))?;
    Ok(SmartPasteOutcome::Written { path: target.to_string_lossy().replace('\\', "/") })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "//\n// Source code recreated from a .class file by IntelliJ IDEA\n// (powered by Fernflower decompiler)\n//\npackage com.yonyou.demo.service;\n\npublic final class OrderService {\n}\n";

    #[test]
    fn parses_package_and_class_after_the_header() {
        let cleaned = strip_decompiler_header(SAMPLE);
        assert!(cleaned.starts_with("package com.yonyou.demo.service;"));
        assert_eq!(parse_package(&cleaned).as_deref(), Some("com.yonyou.demo.service"));
        assert_eq!(extract_class_name(&cleaned).as_deref(), Some("OrderService"));
    }

    #[test]
    fn modifiers_and_interface_enum_are_recognized() {
        assert_eq!(extract_class_name("abstract class Foo {}").as_deref(), Some("Foo"));
        assert_eq!(extract_class_name("public interface Bar {}").as_deref(), Some("Bar"));
        assert_eq!(extract_class_name("public static enum Baz {}").as_deref(), Some("Baz"));
        assert_eq!(extract_class_name("package a.b;\n\nclass Impl {}").as_deref(), Some("Impl"));
        assert_eq!(extract_class_name("int class = 3;"), None);
    }

    #[test]
    fn writes_into_package_folders_and_detects_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let outcome = paste(dir.path(), SAMPLE, false).unwrap();
        let SmartPasteOutcome::Written { path } = outcome else { panic!("{outcome:?}") };
        assert!(path.ends_with("com/yonyou/demo/service/OrderService.java"));
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.starts_with("package"));
        assert!(!written.contains("Fernflower"));
        let again = paste(dir.path(), SAMPLE, false).unwrap();
        assert!(matches!(again, SmartPasteOutcome::Exists { .. }));
        let overwritten = paste(dir.path(), SAMPLE, true).unwrap();
        assert!(matches!(overwritten, SmartPasteOutcome::Written { .. }));
    }

    #[test]
    fn reports_missing_package_and_class() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(paste(dir.path(), "class A {}", false).unwrap(), SmartPasteOutcome::NoPackage);
        assert_eq!(paste(dir.path(), "package a.b;", false).unwrap(), SmartPasteOutcome::NoClass);
    }
}
