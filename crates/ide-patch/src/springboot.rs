//! Spring Boot archive restoration: turns a Spring Boot jar / war (or a plain jar) into an
//! IDEA-style Maven project (`src/main/java`, `src/main/resources`, `lib`, `pom.xml`,
//! `README.md`). Mirrors the IntelliJ plugin's `SpringBootRestorer`.

use crate::decompile::Decompiler;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const CLASS_PREFIXES: [&str; 2] = ["BOOT-INF/classes/", "WEB-INF/classes/"];
const LIB_PREFIXES: [&str; 2] = ["BOOT-INF/lib/", "WEB-INF/lib/"];
const MAIN_CLASS_MARKERS: [&[u8]; 2] = [b"SpringBootApplication", b"Lorg/springframework/boot/SpringBootApplication;"];
const MAIN_CLASS_NAME_HINTS: [&str; 5] = ["Application", "Bootstrap", "Startup", "Main", "App"];

pub struct Restored {
    pub layout: String,
    pub main_class: Option<String>,
    pub resource_count: usize,
    pub lib_count: usize,
}

fn contains_ascii(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn could_be_main_class(name: &str) -> bool {
    MAIN_CLASS_NAME_HINTS.iter().any(|hint| name.contains(hint))
}

fn is_main_class(data: &[u8]) -> bool {
    MAIN_CLASS_MARKERS.iter().any(|marker| contains_ascii(data, marker))
}

fn to_class_name(entry_name: &str, class_prefix: Option<&str>) -> String {
    let rel = match class_prefix {
        Some(prefix) => &entry_name[prefix.len().min(entry_name.len())..],
        None => entry_name,
    };
    let rel = rel.strip_suffix(".class").unwrap_or(rel);
    rel.replace('/', ".")
}

fn to_entry_name(class_name: &str, class_prefix: Option<&str>) -> String {
    format!("{}{}.class", class_prefix.unwrap_or(""), class_name.replace('.', "/"))
}

fn read_start_class(manifest: &str) -> Option<String> {
    // Unfold continuation lines (a line starting with a space continues the previous).
    let mut logical: Vec<String> = Vec::new();
    for line in manifest.split('\n') {
        let line = line.trim_end_matches('\r');
        if line.starts_with(' ') {
            if let Some(last) = logical.last_mut() {
                last.push_str(&line[1..]);
            }
        } else if !line.is_empty() {
            logical.push(line.to_owned());
        }
    }
    for line in logical {
        if let Some((key, value)) = line.split_once(':')
            && key.trim().eq_ignore_ascii_case("Start-Class")
        {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}

fn pick_prefix(entries: &[String], candidates: &[&str]) -> Option<String> {
    for candidate in candidates {
        if entries.iter().any(|name| name.starts_with(candidate)) {
            return Some((*candidate).to_owned());
        }
    }
    None
}

fn artifact_id(name: &str) -> String {
    let mut base = name.to_owned();
    if let Some(dot) = base.rfind('.') {
        if dot > 0 {
            base.truncate(dot);
        }
    }
    let cleaned: String =
        base.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '-' }).collect();
    let cleaned = if cleaned.is_empty() { "app".to_owned() } else { cleaned };
    cleaned.to_ascii_lowercase()
}

fn write_pom(pom: &Path, archive_name: &str, lib_dir: &Path, lib_count: usize) -> std::io::Result<()> {
    let artifact = artifact_id(archive_name);
    let mut sb = String::new();
    sb.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    sb.push_str("<project xmlns=\"http://maven.apache.org/POM/4.0.0\"\n");
    sb.push_str("         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"\n");
    sb.push_str("         xsi:schemaLocation=\"http://maven.apache.org/POM/4.0.0 http://maven.apache.org/xsd/maven-4.0.0.xsd\">\n");
    sb.push_str("    <modelVersion>4.0.0</modelVersion>\n");
    sb.push_str("    <groupId>decompiled</groupId>\n");
    sb.push_str(&format!("    <artifactId>{artifact}</artifactId>\n"));
    sb.push_str("    <version>1.0.0</version>\n");
    sb.push_str("    <packaging>jar</packaging>\n");
    sb.push_str(&format!("    <name>{artifact}</name>\n"));
    sb.push_str("    <properties>\n");
    sb.push_str("        <project.build.sourceEncoding>UTF-8</project.build.sourceEncoding>\n");
    sb.push_str("        <maven.compiler.source>8</maven.compiler.source>\n");
    sb.push_str("        <maven.compiler.target>8</maven.compiler.target>\n");
    sb.push_str("    </properties>\n");
    sb.push_str("    <dependencies>\n");
    if lib_count > 0
        && let Ok(entries) = fs::read_dir(lib_dir)
    {
        let mut jars: Vec<String> = entries
            .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
            .filter(|n| n.ends_with(".jar"))
            .collect();
        jars.sort();
        for jar in jars {
            let dep = artifact_id(&jar);
            sb.push_str("        <dependency>\n");
            sb.push_str("            <groupId>unknown</groupId>\n");
            sb.push_str(&format!("            <artifactId>{dep}</artifactId>\n"));
            sb.push_str("            <version>1.0</version>\n");
            sb.push_str("            <scope>system</scope>\n");
            sb.push_str(&format!("            <systemPath>${{project.basedir}}/lib/{jar}</systemPath>\n"));
            sb.push_str("        </dependency>\n");
        }
    }
    sb.push_str("    </dependencies>\n");
    sb.push_str("</project>\n");
    fs::write(pom, sb.as_bytes())
}

fn write_readme(
    readme: &Path,
    layout: &str,
    main_class: Option<&str>,
    class_count: u64,
    resource_count: usize,
    lib_count: usize,
) -> std::io::Result<()> {
    let mut sb = String::new();
    sb.push_str("# 反编译还原的工程\n\n");
    sb.push_str("- 来源包：反编译自原包的二进制产物\n");
    sb.push_str(&format!("- 识别结构：{layout}\n"));
    sb.push_str(&format!("- 反编译类文件：{class_count} 个\n"));
    sb.push_str(&format!("- 配置文件：{resource_count} 个\n"));
    sb.push_str(&format!("- 依赖 jar：{lib_count} 个\n\n"));
    sb.push_str("## 目录说明\n\n");
    sb.push_str("| 目录 | 说明 |\n|---|---|\n");
    sb.push_str("| `src/main/java` | 反编译后的业务源码 |\n");
    sb.push_str("| `src/main/resources` | 配置文件（application.yml / application.properties 等） |\n");
    sb.push_str("| `lib` | 依赖 jar，已以 system scope 写入 pom.xml |\n\n");
    if let Some(main) = main_class.filter(|m| !m.is_empty()) {
        sb.push_str("## 启动类\n\n");
        sb.push_str(&format!("```\n{main}\n```\n\n"));
        sb.push_str("在 IDEA 中右键该类 → Run，或使用 Maven 的 exec 插件启动。\n\n");
    } else {
        sb.push_str("> 未识别到 `@SpringBootApplication` 启动类，请手工指定主类。\n\n");
    }
    sb.push_str("## 注意事项\n\n");
    sb.push_str("- 依赖以 system scope 引用 `lib` 下的 jar，不会自动联网下载。\n");
    sb.push_str("- 反编译代码可能存在变量名、泛型等还原不完整的情况，可按需手工修正。\n");
    fs::write(readme, sb.as_bytes())
}

fn temp_classes_dir() -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("sb-classes-{}-{nanos}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Restores `archive` into `output_dir`.
pub fn restore(
    archive: &Path,
    output_dir: &Path,
    decompiler: &Decompiler,
    is_cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Restored, String> {
    let src_java = output_dir.join("src").join("main").join("java");
    let src_resources = output_dir.join("src").join("main").join("resources");
    let lib_dir = output_dir.join("lib");
    fs::create_dir_all(&src_java).map_err(|e| e.to_string())?;
    fs::create_dir_all(&src_resources).map_err(|e| e.to_string())?;
    fs::create_dir_all(&lib_dir).map_err(|e| e.to_string())?;

    let temp_classes = temp_classes_dir();
    let result = (|| -> Result<Restored, String> {
        let file = fs::File::open(archive).map_err(|e| format!("无法打开 {}：{e}", archive.display()))?;
        let mut jar = zip::ZipArchive::new(file).map_err(|e| format!("不是有效的 jar/war 文件：{e}"))?;
        let mut entries: Vec<String> = Vec::new();
        for i in 0..jar.len() {
            if let Ok(entry) = jar.by_index(i) {
                if !entry.is_dir() {
                    if let Ok(name) = entry.name() {
                        entries.push(name.into_owned());
                    }
                }
            }
        }
        let class_prefix = pick_prefix(&entries, &CLASS_PREFIXES);
        let lib_prefix = pick_prefix(&entries, &LIB_PREFIXES);
        let layout = if class_prefix.is_some() && lib_prefix.is_some() {
            if class_prefix.as_deref().is_some_and(|p| p.starts_with("BOOT-INF")) {
                "Spring Boot jar"
            } else {
                "Spring Boot war"
            }
        } else if class_prefix.is_some() {
            if class_prefix.as_deref().is_some_and(|p| p.starts_with("BOOT-INF")) {
                "Spring Boot jar(无 lib)"
            } else {
                "Web 应用 war(无 lib)"
            }
        } else {
            "普通 jar"
        }
        .to_owned();

        let manifest_main = jar
            .by_name("META-INF/MANIFEST.MF")
            .ok()
            .and_then(|mut entry| {
                let mut text = String::new();
                entry.read_to_string(&mut text).ok().map(|_| text)
            })
            .and_then(|text| read_start_class(&text));
        let mut main_class: Option<String> = None;
        if let Some(candidate) = manifest_main.clone()
            && entries.iter().any(|n| *n == to_entry_name(&candidate, class_prefix.as_deref()))
        {
            main_class = Some(candidate);
        }

        // 2. 业务类 → 临时目录
        for (index, name) in entries.iter().enumerate() {
            let _ = index;
            let Some(prefix) = class_prefix.as_deref() else {
                if name.starts_with("META-INF/") {
                    continue;
                }
                // 普通 jar：只看 class；带目录的条目 (含 '/') 仍按原层级处理（与插件一致）
                if !name.ends_with(".class") {
                    continue;
                }
                if is_cancelled() {
                    return Err("已取消".to_owned());
                }
                let Ok(mut entry) = jar.by_name(name) else { continue };
                let mut data = Vec::new();
                entry.read_to_end(&mut data).map_err(|e| e.to_string())?;
                let target = temp_classes.join(name.replace('/', std::path::MAIN_SEPARATOR_STR));
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                fs::write(&target, &data).map_err(|e| e.to_string())?;
                if main_class.is_none() && could_be_main_class(name) && is_main_class(&data) {
                    main_class = Some(to_class_name(name, None));
                }
                continue;
            };
            if !name.starts_with(prefix) {
                continue;
            }
            if !name.ends_with(".class") {
                continue;
            }
            if is_cancelled() {
                return Err("已取消".to_owned());
            }
            let Ok(mut entry) = jar.by_name(name) else { continue };
            let mut data = Vec::new();
            entry.read_to_end(&mut data).map_err(|e| e.to_string())?;
            let rel = &name[prefix.len()..];
            let target = temp_classes.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::write(&target, &data).map_err(|e| e.to_string())?;
            if main_class.is_none() && could_be_main_class(name) && is_main_class(&data) {
                main_class = Some(to_class_name(name, Some(prefix)));
            }
        }

        // 3. 配置文件（业务类目录下的非 class 文件）→ src/main/resources
        let mut resource_count = 0usize;
        if let Some(prefix) = class_prefix.as_deref() {
            for name in &entries {
                if !name.starts_with(prefix) || name.ends_with(".class") {
                    continue;
                }
                let rel = &name[prefix.len()..];
                if rel.is_empty() {
                    continue;
                }
                let Ok(mut entry) = jar.by_name(name) else { continue };
                let mut data = Vec::new();
                entry.read_to_end(&mut data).map_err(|e| e.to_string())?;
                let target = src_resources.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                fs::write(&target, &data).map_err(|e| e.to_string())?;
                resource_count += 1;
            }
        }

        // 4. war 的 web 根目录内容 → src/main/resources
        if class_prefix.as_deref().is_some_and(|p| p.starts_with("WEB-INF")) {
            for name in &entries {
                if name.starts_with("WEB-INF/") {
                    continue;
                }
                let Ok(mut entry) = jar.by_name(name) else { continue };
                let mut data = Vec::new();
                entry.read_to_end(&mut data).map_err(|e| e.to_string())?;
                let target = src_resources.join(name.replace('/', std::path::MAIN_SEPARATOR_STR));
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                fs::write(&target, &data).map_err(|e| e.to_string())?;
                resource_count += 1;
            }
        }

        // 5. 依赖 jar → lib
        let mut lib_count = 0usize;
        if let Some(prefix) = lib_prefix.as_deref() {
            for name in &entries {
                if !name.starts_with(prefix) || !name.ends_with(".jar") {
                    continue;
                }
                let file_name = name.rsplit('/').next().unwrap_or(name);
                let Ok(mut entry) = jar.by_name(name) else { continue };
                let mut data = Vec::new();
                entry.read_to_end(&mut data).map_err(|e| e.to_string())?;
                fs::write(lib_dir.join(file_name), &data).map_err(|e| e.to_string())?;
                lib_count += 1;
            }
        }

        // 6. 反编译业务类
        decompiler.decompile_dir(&temp_classes, &src_java, false, is_cancelled)?;

        let class_count = decompiler.stats().success;
        let archive_name = archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        write_pom(&output_dir.join("pom.xml"), &archive_name, &lib_dir, lib_count).map_err(|e| e.to_string())?;
        write_readme(
            &output_dir.join("README.md"),
            &layout,
            main_class.as_deref(),
            class_count,
            resource_count,
            lib_count,
        )
        .map_err(|e| e.to_string())?;
        Ok(Restored { layout, main_class, resource_count, lib_count })
    })();
    let _ = fs::remove_dir_all(&temp_classes);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    fn write_jar(path: &Path, files: &[(&str, &[u8])]) {
        let mut writer = ZipWriter::new(fs::File::create(path).unwrap());
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, data) in files {
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
    }

    #[test]
    fn restores_spring_boot_jar_layout_without_decompiling_classes() {
        let dir = tempfile::tempdir().unwrap();
        let jar = dir.path().join("demo-app.jar");
        let manifest = "Manifest-Version: 1.0\r\nStart-Class: com.demo.DemoApplication\r\n\r\n";
        write_jar(
            &jar,
            &[
                ("META-INF/MANIFEST.MF", manifest.as_bytes()),
                ("BOOT-INF/classes/application.yml", b"server:\n  port: 8080\n"),
                ("BOOT-INF/classes/com/demo/DemoApplication.class", b"not really bytecode"),
                ("BOOT-INF/lib/spring-core-5.3.0.jar", b"jarbytes"),
            ],
        );
        let out = dir.path().join("restored");
        let decompiler = Decompiler::new();
        // The bogus class file will fail in CFR, but the layout, resources, libs and metadata
        // are still produced.
        let restored = restore(&jar, &out, &decompiler, &|| false).unwrap();
        assert_eq!(restored.layout, "Spring Boot jar");
        assert_eq!(restored.main_class.as_deref(), Some("com.demo.DemoApplication"));
        assert_eq!(restored.resource_count, 1);
        assert_eq!(restored.lib_count, 1);
        assert!(out.join("src/main/resources/application.yml").is_file());
        assert!(out.join("lib/spring-core-5.3.0.jar").is_file());
        assert!(out.join("src/main/java").is_dir());
        let pom = fs::read_to_string(out.join("pom.xml")).unwrap();
        assert!(pom.contains("<artifactId>demo-app</artifactId>"));
        assert!(pom.contains("spring-core-5.3.0.jar"));
        let readme = fs::read_to_string(out.join("README.md")).unwrap();
        assert!(readme.contains("Spring Boot jar"));
        assert!(readme.contains("com.demo.DemoApplication"));
    }

    #[test]
    fn parses_manifest_start_class_with_continuation() {
        let manifest = "Manifest-Version: 1.0\r\nStart-Class: com.demo.\r\n DemoApplication\r\n";
        assert_eq!(read_start_class(manifest).as_deref(), Some("com.demo.DemoApplication"));
        assert_eq!(artifact_id("My App!.war"), "my-app-");
    }
}
