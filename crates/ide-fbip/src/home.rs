//! `home/ierp/bin/prop.xml` (datasources, security datasource, domain) and
//! `home/ierp/bin/dbdriverset.xml` (database types and JDBC drivers) — the plugin's
//! `PropXml` / `PropInfo` / `DataSourceMeta`, plus the JDBC URL helpers of `ToolUtils`.
//!
//! The prop file is GB2312 text with a fixed hand-formatted layout; only the
//! `<dataSource>…</dataSource>` blocks and `<securityDataSource>` are rewritten so the rest
//! of the file survives byte for byte.

use crate::crypto;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;

/// One `<dataSource>` block of `prop.xml`; `password` is stored encrypted when the home
/// sets `isEncode` and is decrypted on load / re-encoded on save.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DataSourceMeta {
    pub name: String,
    pub oid_mark: String,
    pub database_url: String,
    pub user: String,
    pub password: String,
    pub driver_class: String,
    pub database_type: String,
    pub max_con: String,
    pub min_con: String,
    pub data_source_class: String,
    pub xa_data_source_class: String,
    pub con_increment: String,
    pub con_in_use: String,
    pub con_idle: String,
    pub is_base: bool,
}

impl DataSourceMeta {
    /// A datasource with the plugin's `new DataSourceMeta()` defaults.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            data_source_class: "nc.bs.mw.ejb.xares.IerpDataSource".into(),
            xa_data_source_class: "nc.bs.mw.ejb.xares.IerpXADataSource".into(),
            max_con: "50".into(),
            min_con: "1".into(),
            ..Self::default()
        }
    }
}

/// The `<domain>` block's first listening address, used by the client launch.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DomainAddress {
    pub scheme: String,
    pub address: String,
    pub port: String,
}

/// What of `prop.xml` this tool reads and writes.
#[derive(Clone, Debug, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HomeProp {
    pub is_encode: bool,
    pub security_data_source: String,
    pub datasources: Vec<DataSourceMeta>,
    pub domain: Option<DomainAddress>,
}

/// One `<driver>` of a `<database>` entry in `dbdriverset.xml`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DriverInfo {
    pub driver_type: String,
    /// Comma separated paths relative to the home (or to `home/driver`).
    pub driver_lib: String,
    pub driver_class: String,
    pub driver_url: String,
    pub max_con: String,
    pub min_con: String,
}

/// One `<database>` of `dbdriverset.xml`; the combo box shows [`Self::display`].
#[derive(Clone, Debug, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseDriverInfo {
    pub database_type: String,
    pub database_subtype: String,
    pub drivers: Vec<DriverInfo>,
}

impl DatabaseDriverInfo {
    /// `DatabaseDriverInfo.toString()`: the sub type when set, else the type.
    pub fn display(&self) -> String {
        if self.database_subtype.trim().is_empty() { self.database_type.clone() } else { self.database_subtype.clone() }
    }
}

fn prop_path(home: &Path) -> std::path::PathBuf {
    home.join("ierp").join("bin").join("prop.xml")
}

fn driver_set_paths(home: &Path) -> [std::path::PathBuf; 2] {
    [home.join("ierp").join("bin").join("dbdriverset.xml"), home.join("bin").join("dbdriverset.xml")]
}

/// Reads `prop.xml`; `Err` when the file is missing or unparsable.
pub fn load_prop(home: &Path) -> Result<HomeProp, String> {
    let path = prop_path(home);
    let bytes = std::fs::read(&path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let text = encoding_rs::GBK.decode(&bytes).0.into_owned();
    let mut prop = HomeProp::default();
    prop.is_encode = tag_value(&text, "isEncode").map(|v| v == "true").unwrap_or(false);
    prop.security_data_source = tag_value(&text, "securityDataSource").unwrap_or_default();
    for block in blocks(&text, "dataSource") {
        let mut meta = DataSourceMeta::default();
        meta.name = field(&block, "dataSourceName");
        meta.oid_mark = field(&block, "oidMark");
        meta.database_url = field(&block, "databaseUrl");
        meta.user = field(&block, "user");
        meta.driver_class = field(&block, "driverClassName");
        meta.database_type = field(&block, "databaseType");
        meta.max_con = field(&block, "maxCon");
        meta.min_con = field(&block, "minCon");
        meta.data_source_class = field(&block, "dataSourceClassName");
        meta.xa_data_source_class = field(&block, "xaDataSourceClassName");
        meta.con_increment = field(&block, "conIncrement");
        meta.con_in_use = field(&block, "conInUse");
        meta.con_idle = field(&block, "conIdle");
        meta.is_base = field(&block, "isBase") == "true";
        let stored = field(&block, "password");
        // Only an encoded home stores ciphertext (`PropInfo.setDataSource` gates the
        // decrypt on isEncode too); decoding plaintext would corrupt the password.
        meta.password = if prop.is_encode && !stored.is_empty() {
            crypto::decrypt_password(home, &stored).unwrap_or(stored)
        } else {
            stored
        };
        if !meta.name.is_empty() {
            prop.datasources.push(meta);
        }
    }
    prop.domain = parse_domain(&text);
    Ok(prop)
}

/// Rewrites the `<dataSource>` blocks and `<securityDataSource>`, leaving the rest of the
/// file untouched. Passwords are encoded the way `PropInfo.setDataSource` does.
pub fn save_datasources(home: &Path, metas: &[DataSourceMeta], security_data_source: &str) -> Result<(), String> {
    let path = prop_path(home);
    let bytes = std::fs::read(&path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let text = encoding_rs::GBK.decode(&bytes).0.into_owned();
    let is_encode = tag_value(&text, "isEncode").map(|v| v == "true").unwrap_or(false);

    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    // Splice every <dataSource> block: the first is replaced by all new blocks, the rest dropped.
    let mut first = true;
    while let Some(start) = rest.find("<dataSource>") {
        let end = rest[start..]
            .find("</dataSource>")
            .map(|i| start + i + "</dataSource>".len())
            .ok_or_else(|| "prop.xml: unterminated <dataSource>".to_owned())?;
        out.push_str(&rest[..start]);
        if first {
            for meta in metas {
                out.push_str(&render_datasource(meta, is_encode));
            }
            first = false;
        }
        rest = &rest[end..];
    }
    if first {
        // No existing block: insert before the closing tag.
        let insert = rest.rfind("</root>").ok_or_else(|| "prop.xml: no </root>".to_owned())?;
        out.push_str(&rest[..insert]);
        for meta in metas {
            out.push_str(&render_datasource(meta, is_encode));
        }
        out.push_str(&rest[insert..]);
    } else {
        out.push_str(rest);
    }

    // <securityDataSource>old</securityDataSource>
    let mut replaced = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while let Some(start) = rest.find("<securityDataSource>") {
        let end = rest[start..]
            .find("</securityDataSource>")
            .map(|i| start + i + "</securityDataSource>".len())
            .ok_or_else(|| "prop.xml: unterminated <securityDataSource>".to_owned())?;
        replaced.push_str(&rest[..start]);
        replaced.push_str(&format!("<securityDataSource>{security_data_source}</securityDataSource>"));
        rest = &rest[end..];
    }
    if replaced.is_empty() {
        return Err("prop.xml: no <securityDataSource>".into());
    }
    replaced.push_str(rest);

    let (encoded, _, _) = encoding_rs::GBK.encode(&replaced);
    std::fs::write(&path, &encoded).map_err(|e| format!("Cannot write {}: {e}", path.display()))
}

fn render_datasource(meta: &DataSourceMeta, is_encode: bool) -> String {
    let password = crypto::encode_password(is_encode, &meta.password);
    let flag = |b: bool| if b { "true" } else { "false" };
    let con = |v: &String| if v.is_empty() { "0".to_owned() } else { v.clone() };
    let max_con = if meta.max_con.is_empty() { "50".into() } else { meta.max_con.clone() };
    let min_con = if meta.min_con.is_empty() { "1".into() } else { meta.min_con.clone() };
    format!(
        "<dataSource>\n  \
         <dataSourceName>{}</dataSourceName>\n  \
         <oidMark>{}</oidMark>\n  \
         <databaseUrl>{}</databaseUrl>\n  \
         <user>{}</user>\n  \
         <password>{}</password>\n  \
         <driverClassName>{}</driverClassName>\n  \
         <databaseType>{}</databaseType>\n  \
         <maxCon>{max_con}</maxCon>\n  \
         <minCon>{min_con}</minCon>\n  \
         <dataSourceClassName>{}</dataSourceClassName>\n  \
         <xaDataSourceClassName>{}</xaDataSourceClassName>\n  \
         <conIncrement>{}</conIncrement>\n  \
         <conInUse>{}</conInUse>\n  \
         <conIdle>{}</conIdle>\n  \
         <isBase>{}</isBase>\n\
         </dataSource>\n",
        meta.name,
        meta.oid_mark,
        meta.database_url,
        meta.user,
        xml_escape(&password),
        meta.driver_class,
        meta.database_type,
        meta.data_source_class,
        meta.xa_data_source_class,
        con(&meta.con_increment),
        con(&meta.con_in_use),
        con(&meta.con_idle),
        flag(meta.is_base),
    )
}

fn xml_escape(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The text of the first `<tag>…</tag>` at any depth.
fn tag_value(text: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&close)? + start;
    Some(text[start..end].to_owned())
}

fn field(block: &str, tag: &str) -> String {
    tag_value(block, tag).unwrap_or_default()
}

/// Every `<tag>…</tag>` block of `text`.
fn blocks(text: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(&open) {
        let Some(len) = rest[start..].find(&close) else { break };
        out.push(rest[start..start + len + close.len()].to_owned());
        rest = &rest[start + len + close.len()..];
    }
    out
}

/// The first `<http>` / `<https>` / `<ajp>` address of `<domain><server>`.
fn parse_domain(text: &str) -> Option<DomainAddress> {
    let domain_start = text.find("<domain>")?;
    let domain_end = text[domain_start..].find("</domain>").map(|i| domain_start + i)?;
    let domain = &text[domain_start..domain_end];
    for scheme in ["http", "https", "ajp"] {
        for block in blocks(domain, scheme) {
            let address = field(&block, "address");
            let port = field(&block, "port");
            if !address.is_empty() {
                return Some(DomainAddress { scheme: scheme.into(), address, port });
            }
        }
    }
    None
}

/// Reads `dbdriverset.xml` (`ierp/bin` first, then `bin`).
pub fn load_drivers(home: &Path) -> Result<Vec<DatabaseDriverInfo>, String> {
    let path =
        driver_set_paths(home).into_iter().find(|p| p.is_file()).ok_or_else(|| "Profile is not found.".to_owned())?;
    let bytes = std::fs::read(&path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let text = encoding_rs::UTF_8.decode(&bytes).0.into_owned();
    let mut out = Vec::new();
    for db_block in blocks(&text, "database") {
        // The block nests <driver>…</driver> children; only the type tags are top-level here.
        let database_type = field(&db_block, "databaseType");
        let database_subtype = field(&db_block, "databaseSubType");
        let mut drivers = Vec::new();
        let mut rest = db_block.as_str();
        while let Some(start) = rest.find("<driver>") {
            let Some(len) = rest[start..].find("</driver>") else { break };
            let block = &rest[start..start + len + "</driver>".len()];
            drivers.push(DriverInfo {
                driver_type: field(block, "driverType"),
                driver_lib: field(block, "driverLib"),
                driver_class: field(block, "driverClass"),
                driver_url: field(block, "driverUrl"),
                max_con: field(block, "maxCon"),
                min_con: field(block, "minCon"),
            });
            rest = &rest[start + len + "</driver>".len()..];
        }
        if !database_type.is_empty() {
            out.push(DatabaseDriverInfo { database_type, database_subtype, drivers });
        }
    }
    Ok(out)
}

/// `ToolUtils.isJDBCUrl`: false only for the ODBC shape `^[^:]+:[^:]+:[^:]+$` — three
/// non-empty colon segments and nothing else (`jdbc:oracle:thin`).
pub fn is_jdbc_url(url: &str) -> bool {
    if url.matches(':').count() != 2 {
        return true;
    }
    let segments: Vec<&str> = url.split(':').collect();
    !(segments.len() == 3 && segments.iter().all(|s| !s.is_empty()))
}

/// `ToolUtils.getJDBCInfo`: `(host, port, database)` of a JDBC URL.
pub fn jdbc_info(url: &str) -> Option<(String, String, String)> {
    let after_marker = marker_pos(url, false)?;
    let rest = &url[after_marker..];
    let host_end = rest.find(|c| c == ':' || c == ';')?;
    if host_end == 0 {
        return None;
    }
    let host = rest[..host_end].to_owned();
    let mut pos = host_end;
    let mut port = String::new();
    if rest[pos..].starts_with(':') {
        let digits_start = pos + 1;
        let digits_end = digits_start + rest[digits_start..].chars().take_while(|c| c.is_ascii_digit()).count();
        if digits_end > digits_start {
            port = rest[digits_start..digits_end].to_owned();
            pos = digits_end;
        }
    }
    // `.*?[=:/]` — the separator before the database name.
    let sep = rest[pos..].find(['=', ':', '/'])? + pos;
    let db_start = sep + 1;
    let db_end = rest[db_start..].find(['<', ';']).map(|i| db_start + i).unwrap_or(rest.len());
    if db_end == db_start {
        return None;
    }
    Some((host, port, rest[db_start..db_end].to_owned()))
}

/// `ToolUtils.getJDBCUrl`: rebuilds `example` around new host / port / database.
pub fn jdbc_url(example: &str, database: &str, host: &str, port: &str) -> String {
    let Some(after_marker) = marker_pos(example, true) else { return example.to_owned() };
    let prefix = &example[..after_marker];
    let rest = &example[after_marker..];
    let host_end = rest.find(|c| c == ':' || c == ';').unwrap_or(rest.len());
    if host_end == 0 {
        return example.to_owned();
    }
    let mut pos = host_end;
    let mut port_part = String::new();
    if rest[pos..].starts_with(':') {
        let digits_start = pos + 1;
        let digits_end = digits_start + rest[digits_start..].chars().take_while(|c| c.is_ascii_digit()).count();
        if digits_end > digits_start {
            port_part = rest[pos..digits_end].to_owned();
            pos = digits_end;
        }
    }
    let Some(sep_rel) = rest[pos..].find(['=', ':', '/']) else { return example.to_owned() };
    let sep = pos + sep_rel;
    let db_start = sep + 1;
    let db_end = rest[db_start..].find(['<', ';']).map(|i| db_start + i).unwrap_or(rest.len());
    let db_part = &rest[db_start..db_end];
    let tail = &rest[db_end..];

    let mut out = String::with_capacity(example.len());
    out.push_str(prefix);
    out.push_str(host);
    if !port.is_empty() {
        out.push(':');
        out.push_str(port);
    } else {
        out.push_str(&port_part);
    }
    // Java's group(4) `.*?[=:/]` starts after the port, so only the separator segment
    // (`/`, `;database=` …) is kept — never the old host or port.
    out.push_str(&rest[pos..sep + 1]);
    out.push_str(database);
    if let Some(q) = db_part.find('?') {
        out.push_str(&db_part[q..]);
    }
    out.push_str(tail);
    out
}

/// `ToolUtils.getODBCUrl`: replaces the segment after the last `:` (ODBC style URLs).
pub fn odbc_url(example: &str, database: &str) -> String {
    match example.rfind(':') {
        Some(i) => format!("{}{}", &example[..i + 1], database),
        None => database.to_owned(),
    }
}

/// Position just after the first (or last, when `last`) `//` or `@` of `url`.
fn marker_pos(url: &str, last: bool) -> Option<usize> {
    let bytes = url.as_bytes();
    let mut found = None;
    for i in 0..bytes.len() {
        let double = i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/';
        let at = bytes[i] == b'@';
        if double || at {
            let end = if double { i + 2 } else { i + 1 };
            if last {
                found = Some(end);
            } else if found.is_none() {
                return Some(end);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("ierp/bin")).unwrap();
        dir
    }

    fn write_prop(dir: &Path, body: &str) {
        let text = format!(
            "<?xml version=\"1.0\" encoding=\"GB2312\" standalone=\"no\"?>\n<root ClassType=\"com.yonyou.util.prop.PropInfo\">\n{body}\n</root>\n"
        );
        let (encoded, _, _) = encoding_rs::GBK.encode(&text);
        std::fs::write(dir.join("ierp/bin/prop.xml"), &encoded).unwrap();
    }

    #[test]
    fn loads_and_saves_datasources_round_trip() {
        let dir = home();
        write_prop(
            dir.path(),
            r#"    <isEncode>true</isEncode>
    <securityDataSource>design</securityDataSource>
    <dataSource>
        <dataSourceName>design</dataSourceName>
        <oidMark>A1</oidMark>
        <databaseUrl>jdbc:mysql://127.0.0.1:3306/biz</databaseUrl>
        <user>root</user>
        <password>fhkjjjimdphmoecm</password>
        <driverClassName>com.mysql.cj.jdbc.Driver</driverClassName>
        <databaseType>MYSQL8</databaseType>
        <maxCon>50</maxCon>
        <minCon>1</minCon>
        <dataSourceClassName>nc.bs.mw.ejb.xares.IerpDataSource</dataSourceClassName>
        <xaDataSourceClassName>nc.bs.mw.ejb.xares.IerpXADataSource</xaDataSourceClassName>
        <conIncrement>0</conIncrement>
        <conInUse>0</conInUse>
        <conIdle>0</conIdle>
        <isBase>true</isBase>
    </dataSource>"#,
        );
        let prop = load_prop(dir.path()).unwrap();
        assert!(prop.is_encode);
        assert_eq!(prop.security_data_source, "design");
        assert_eq!(prop.datasources.len(), 1);
        assert_eq!(prop.datasources[0].name, "design");
        // The stored `fhkjjjimdphmoecm` is `123456` (crypto::des_encode).
        assert_eq!(prop.datasources[0].password, "123456");
        assert!(prop.datasources[0].is_base);

        let mut extra = prop.datasources[0].clone();
        extra.name = "test2".into();
        extra.is_base = false;
        save_datasources(dir.path(), &[prop.datasources[0].clone(), extra], "design").unwrap();

        let reread = load_prop(dir.path()).unwrap();
        assert_eq!(reread.datasources.len(), 2);
        assert_eq!(reread.datasources[1].name, "test2");
        assert_eq!(reread.datasources[0].password, "123456");
        assert_eq!(reread.security_data_source, "design");
        // Unrelated content survives.
        let text =
            encoding_rs::GBK.decode(&std::fs::read(dir.path().join("ierp/bin/prop.xml")).unwrap()).0.into_owned();
        assert!(text.contains("ClassType=\"com.yonyou.util.prop.PropInfo\""));
        assert!(text.contains("<isEncode>true</isEncode>"));
        // Passwords are stored encoded again.
        assert!(text.contains("<password>fhkjjjimdphmoecm</password>"));
    }

    #[test]
    fn keeps_plaintext_passwords_when_the_home_does_not_encode() {
        let dir = home();
        write_prop(
            dir.path(),
            r#"    <isEncode>false</isEncode>
    <securityDataSource>design</securityDataSource>
    <dataSource>
        <dataSourceName>design</dataSourceName>
        <oidMark>A1</oidMark>
        <databaseUrl>jdbc:mysql://127.0.0.1:3306/biz</databaseUrl>
        <user>root</user>
        <password>root123</password>
        <driverClassName>com.mysql.cj.jdbc.Driver</driverClassName>
        <databaseType>MYSQL8</databaseType>
        <maxCon>50</maxCon>
        <minCon>1</minCon>
        <dataSourceClassName>nc.bs.mw.ejb.xares.IerpDataSource</dataSourceClassName>
        <xaDataSourceClassName>nc.bs.mw.ejb.xares.IerpXADataSource</xaDataSourceClassName>
        <conIncrement>0</conIncrement>
        <conInUse>0</conInUse>
        <conIdle>0</conIdle>
        <isBase>true</isBase>
    </dataSource>"#,
        );
        let prop = load_prop(dir.path()).unwrap();
        assert!(!prop.is_encode);
        assert_eq!(prop.datasources[0].password, "root123");
        // Saving again keeps it plaintext (encode_password honours isEncode).
        save_datasources(dir.path(), &prop.datasources, "design").unwrap();
        let reread = load_prop(dir.path()).unwrap();
        assert_eq!(reread.datasources[0].password, "root123");
        let text =
            encoding_rs::GBK.decode(&std::fs::read(dir.path().join("ierp/bin/prop.xml")).unwrap()).0.into_owned();
        assert!(text.contains("<password>root123</password>"));
    }

    #[test]
    fn reads_the_domain_address() {
        let dir = home();
        write_prop(
            dir.path(),
            r#"    <domain>
        <server>
            <http>
                <address>127.0.0.1</address>
                <port>8090</port>
            </http>
        </server>
    </domain>
    <isEncode>false</isEncode>
    <securityDataSource>design</securityDataSource>"#,
        );
        let prop = load_prop(dir.path()).unwrap();
        assert!(!prop.is_encode);
        assert_eq!(
            prop.domain,
            Some(DomainAddress { scheme: "http".into(), address: "127.0.0.1".into(), port: "8090".into() })
        );
    }

    #[test]
    fn parses_dbdriverset() {
        let dir = home();
        std::fs::write(
            dir.path().join("ierp/bin/dbdriverset.xml"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<databaseDriverSet>
	<database>
		<databaseType>MYSQL8</databaseType>
		<driver>
			<driverType>JDBC</driverType>
			<driverLib>mysql8/mysql-connector-j.jar</driverLib>
			<driverClass>com.mysql.cj.jdbc.Driver</driverClass>
			<driverUrl>jdbc:mysql://127.0.0.1:3306/db?useSSL=false</driverUrl>
			<maxCon>50</maxCon>
			<minCon>10</minCon>
		</driver>
	</database>
	<database>
		<databaseType>POSTGRESQL</databaseType>
		<databaseSubType>GAUSSDB</databaseSubType>
		<driver>
			<driverType>JDBC</driverType>
			<driverLib>postgresql/postgresql.jar</driverLib>
			<driverClass>org.postgresql.Driver</driverClass>
			<driverUrl>jdbc:postgresql://127.0.0.1:5432/db</driverUrl>
		</driver>
	</database>
</databaseDriverSet>"#,
        )
        .unwrap();
        let drivers = load_drivers(dir.path()).unwrap();
        assert_eq!(drivers.len(), 2);
        assert_eq!(drivers[0].database_type, "MYSQL8");
        assert_eq!(drivers[0].display(), "MYSQL8");
        assert_eq!(drivers[0].drivers[0].driver_class, "com.mysql.cj.jdbc.Driver");
        assert_eq!(drivers[0].drivers[0].driver_lib, "mysql8/mysql-connector-j.jar");
        assert_eq!(drivers[1].display(), "GAUSSDB");
        assert_eq!(drivers[1].drivers.len(), 1);
    }

    #[test]
    fn jdbc_url_helpers_match_the_plugin() {
        assert!(is_jdbc_url("jdbc:mysql://127.0.0.1:3306/biz"));
        assert!(!is_jdbc_url("jdbc:oracle:thin"));

        let (host, port, db) = jdbc_info("jdbc:mysql://127.0.0.1:3306/fbip_v81_20250618").unwrap();
        assert_eq!((host.as_str(), port.as_str(), db.as_str()), ("127.0.0.1", "3306", "fbip_v81_20250618"));

        let rebuilt = jdbc_url("jdbc:mysql://127.0.0.1:3306/fbip_v81_20250618", "newdb", "192.168.1.9", "3307");
        assert_eq!(rebuilt, "jdbc:mysql://192.168.1.9:3307/newdb");

        // Query string survives a host change.
        let rebuilt = jdbc_url("jdbc:mysql://h:3306/db?useSSL=false", "x", "h2", "");
        assert_eq!(rebuilt, "jdbc:mysql://h2:3306/x?useSSL=false");

        // ODBC style: `getODBCUrl` replaces the segment after the last colon.
        assert_eq!(odbc_url("PostgreSQL", "newdb"), "newdb");
        assert_eq!(odbc_url("jdbc:odbc:dsn", "newdb"), "jdbc:odbc:newdb");
    }
}
