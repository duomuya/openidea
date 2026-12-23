//! Offline decompilation of a library class with the bundled CFR: the fallback when
//! no language server can resolve the archive entry (`cfr:<hex of its JSON>/<Class>.class`).
//!
//! The URI carries the jar and the entry, so the document needs nothing from the
//! Java model — the same `<scheme>:<hex>/<name>` shape as `javap:` and `git-revision:`.
use crate::Host;
use ide_core::{IdeError, IdeResult, LanguageId};
use ide_lsp::types::VirtualDocument;
use std::path::{Path, PathBuf};

const SCHEME: &str = "cfr:";
/// The entry behind a `cfr:` URI.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfrTarget {
    jar: PathBuf,
    entry: String,
}

/// The `cfr:` URI of one class inside `jar`, its path `/`-separated like the
/// Project view's archive paths.
pub(crate) fn cfr_uri(jar: &Path, entry: &str) -> String {
    let jar = jar.to_string_lossy().replace('\\', "/");
    let json = serde_json::json!({ "jar": jar, "entry": entry }).to_string();
    let encoded: String = json.bytes().map(|b| format!("{b:02x}")).collect();
    let name = entry.rsplit('/').next().unwrap_or(entry);
    format!("{SCHEME}{encoded}/{name}")
}

pub(crate) fn is_cfr_uri(uri: &str) -> bool {
    uri.starts_with(SCHEME)
}

fn cfr_target(uri: &str) -> IdeResult<CfrTarget> {
    let invalid = || IdeError::invalid("invalid CFR URI");
    let encoded = uri.strip_prefix(SCHEME).and_then(|s| s.split('/').next()).ok_or_else(invalid)?;
    if encoded.len() > 32768 || encoded.len() % 2 != 0 || !encoded.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid());
    }
    let bytes = (0..encoded.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&encoded[i..i + 2], 16).map_err(|_| invalid()))
        .collect::<IdeResult<Vec<_>>>()?;
    serde_json::from_slice(&bytes).map_err(|e| IdeError::invalid(e.to_string()))
}

/// The CFR-decompiled source of the class a `cfr:` URI names. Runs the bundled
/// engine (a Java process), so it stays off the async runtime.
pub(crate) async fn cfr_virtual_document(host: &Host, window: &str, uri: &str) -> IdeResult<VirtualDocument> {
    host.require_trust(window)?;
    let target = cfr_target(uri)?;
    let name = target.entry.rsplit('/').next().unwrap_or(&target.entry).to_owned();
    let jar = target.jar.display().to_string();
    let text = host
        .blocking(move || {
            ide_patch::decompile::decompile_entry(&target.jar, &target.entry).map_err(IdeError::unavailable)
        })
        .await?;
    Ok(VirtualDocument {
        uri: uri.into(),
        text,
        language_id: LanguageId::new("java"),
        title: name,
        description: Some(jar),
        decompiled: true,
        encoding: "utf-8".into(),
        has_bom: false,
        can_reload_encoding: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_round_trips_jar_and_entry() {
        let uri = cfr_uri(Path::new("F:/yonyou_home/8.1/lib/foo.jar"), "nc/arcp/Collect.class");
        assert!(is_cfr_uri(&uri));
        assert!(uri.ends_with("/Collect.class"), "{uri}");
        let target = cfr_target(&uri).unwrap();
        assert_eq!(target.entry, "nc/arcp/Collect.class");
        // The jar travels `/`-separated, like the Project view's paths.
        assert_eq!(target.jar.to_string_lossy(), "F:/yonyou_home/8.1/lib/foo.jar");
    }

    #[test]
    fn rejects_foreign_uris() {
        assert!(!is_cfr_uri("jdt://contents/x.jar/a/B.class"));
        assert!(cfr_target("cfr:zz/x.class").is_err());
        assert!(cfr_target("cfr:not-hex/x.class").is_err());
    }
}
