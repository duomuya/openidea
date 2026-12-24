//! Launch specs for the FBIP middleware and the fat client (the plugin's
//! `ServerRunConfiguration` / `ClientRunConfiguration`): the java executable, classpath,
//! main class, VM options and environment of each, with the `$IDEA_FIELD_…$` placeholders
//! resolved to their real values (the plugin left them for the JVM environment to expand).

use crate::home::{self, DomainAddress};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One launch the Run tool window can start (`kind: "shell"`, running `java` directly —
/// openidea has no jdtls classpath for NCC projects, so the classpath is explicit).
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FbipLaunch {
    pub id: String,
    pub name: String,
    /// Run configuration kind: a JVM `application`, so Run starts it directly and
    /// Debug attaches java-debug — the shape the plugin's `ServerRunConfiguration`
    /// launches in IDEA, with the arguments editable in Edit Configurations.
    pub kind: String,
    pub command: String,
    pub args: Vec<String>,
    pub cwd: String,
    pub env: BTreeMap<String, String>,
    /// DAP adapter that can debug it.
    pub debug_adapter: Option<String>,
    /// Project-relative module the launch belongs to (`""` = the root module).
    pub module: String,
    /// Launch parameters (e.g. `shortenCommandLine` for the classpath).
    pub params: BTreeMap<String, String>,
}

fn java_executable(home: &Path) -> String {
    let exe = if cfg!(windows) { "java.exe" } else { "java" };
    let candidate = java_home(home).join("bin").join(exe);
    if candidate.is_file() {
        return candidate.to_string_lossy().replace('\\', "/");
    }
    exe.to_owned()
}

/// The JDK a launch runs with, as `uapSetupCmdLine.bat` picks it: the environment's
/// `JAVA_HOME` when it names a real JDK, else the Home's own `ufjdk`.
fn java_home(home: &Path) -> PathBuf {
    let exe = if cfg!(windows) { "java.exe" } else { "java" };
    if let Some(java_home) = std::env::var_os("JAVA_HOME").map(PathBuf::from)
        && java_home.join("bin").join(exe).is_file()
    {
        return java_home;
    }
    home.join("ufjdk")
}

/// `ServerRunConfiguration.getMainClassName`: `ufmiddle.start.tomcat.StartDirectServer`,
/// unless `middleware/core.jar` (or `tomcat.jar`) holds the `wj` variant.
fn middleware_main_class(home: &Path) -> String {
    for jar_name in ["core.jar", "tomcat.jar"] {
        let jar = home.join("middleware").join(jar_name);
        let Ok(file) = std::fs::File::open(&jar) else { continue };
        let Ok(mut archive) = zip::ZipArchive::new(file) else { continue };
        for i in 0..archive.len() {
            let Ok(entry) = archive.by_index(i) else { continue };
            let Ok(name) = entry.name() else { continue };
            if name.starts_with("ufmiddle") && name.contains("StartDirectServer.class") && name.contains("wj") {
                return "ufmiddle.start.wj.StartDirectServer".into();
            }
        }
    }
    "ufmiddle.start.tomcat.StartDirectServer".to_owned()
}

/// `ServerRunConfiguration.getVMParameters` (the default template), with the
/// `$IDEA_FIELD_…$` placeholders replaced and the Java 17 `--add-opens` block appended
/// when the home's JDK is 17+.
fn middleware_vm_args(home: &Path, hotwebs: &str, ex_modules: &str) -> Vec<String> {
    let home_str = home.to_string_lossy().replace('\\', "/");
    let template = [
        format!("-Dnc.exclude.modules={ex_modules}"),
        "-Dnc.runMode=develop".to_owned(),
        format!("-Dnc.server.location={home_str}"),
        format!("-DEJBConfigDir={home_str}/ejbXMLs"),
        format!("-Dorg.owasp.esapi.resources={home_str}/ierp/bin/esapi"),
        format!("-DExtServiceConfigDir={home_str}/ejbXMLs"),
        format!("-Duap.hotwebs={hotwebs}"),
        "-Duap.disable.codescan=false".to_owned(),
        "-Xmx1024m".to_owned(),
        "-Dfile.encoding=UTF-8".to_owned(),
        "-Duser.timezone=GMT+8".to_owned(),
    ];
    let mut args: Vec<String> = template.into_iter().collect();
    if java_major(home).is_some_and(|major| major >= 17) {
        for module in [
            "java.base/java.lang",
            "java.base/java.lang.reflect",
            "java.base/jdk.internal.reflect",
            "java.base/java.lang.invoke",
            "java.base/java.io",
            "java.base/java.nio.charset",
            "java.base/java.net",
            "java.base/java.util.concurrent",
            "java.base/java.util.concurrent.atomic",
            "java.base/java.util",
            "java.xml/javax.xml",
            "java.xml/javax.xml.stream",
            "java.rmi/sun.rmi.transport",
            "java.prefs/java.util.prefs",
            "java.naming/javax.naming",
            "java.management/javax.management",
            "jdk.compiler/com.sun.tools.javac.comp",
            "jdk.compiler/com.sun.tools.javac.file",
            "jdk.compiler/com.sun.tools.javac.main",
            "jdk.compiler/com.sun.tools.javac.model",
            "jdk.compiler/com.sun.tools.javac.parser",
            "jdk.compiler/com.sun.tools.javac.processing",
            "jdk.compiler/com.sun.tools.javac.tree",
            "jdk.compiler/com.sun.tools.javac.util",
            "jdk.compiler/com.sun.tools.javac.jvm",
            "java.desktop/java.awt.image",
            "java.desktop/sun.awt",
            "java.base/java.security",
            "java.base/java.lang.ref",
            "java.desktop/javax.swing",
            "java.desktop/javax.accessibility",
            "java.desktop/java.beans",
            "java.desktop/java.awt",
            "java.desktop/sun.swing",
            "java.desktop/java.awt.color",
        ] {
            args.push(format!("--add-opens={module}=ALL-UNNAMED"));
        }
    }
    args
}

/// The `java -version` major version of `home`'s JDK (None when it cannot run).
fn java_major(home: &Path) -> Option<u32> {
    let java = java_executable(home);
    let output = std::process::Command::new(&java).arg("-version").output().ok()?;
    let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    // `openjdk version "17.0.9"` or `java version "1.8.0_391"`.
    let start = text.find('"')? + 1;
    let end = text[start..].find('"')? + start;
    let version = &text[start..end];
    let major: u32 = version.split('.').next()?.parse().ok()?;
    Some(if major == 1 { version.split('.').nth(1)?.parse().ok()? } else { major })
}

/// `ClientRunConfiguration.getVMParameters` (the default template).
fn client_vm_args(server_ip: &str, server_port: &str) -> Vec<String> {
    [
        "-Dnc.runMode=develop".to_owned(),
        format!("-Dnc.jstart.server={server_ip}"),
        format!("-Dnc.jstart.port={server_port}"),
        "-Xmx1024m".to_owned(),
        "-Dnc.fi.autogenfile=N".to_owned(),
    ]
    .into()
}

/// `ClientDebugAction`: the address of the first `http` / `https` / `ajp` listener in
/// `prop.xml`'s domain, defaulting to `127.0.0.1:80`.
fn client_address(home: &Path) -> (String, String) {
    let fallback = ("127.0.0.1".to_owned(), "80".to_owned());
    match home::load_prop(home).ok().and_then(|p| p.domain) {
        Some(DomainAddress { address, port, .. }) if !address.is_empty() => {
            (address, if port.is_empty() { fallback.1 } else { port })
        }
        _ => fallback,
    }
}

/// The middleware ("启动FBIP中间件") launch, the way the Home's `startup.bat` starts it:
/// `nc.bs.mw.start.NCStarter` with the four jars `uapSetupCmdLine.bat` puts on
/// `NC_CLASSPATH`, its properties and its environment. That is the launch that serves the
/// webapps within minutes (a full-home classpath makes the server crawl); its server JVM
/// listens for JDWP on port [`JDWP_PORT`], which Debug attaches to.
pub fn middleware_launch(home: &Path) -> Result<FbipLaunch, String> {
    if !home.is_dir() {
        return Err("请先进行Home配置".into());
    }
    let home_str = home.to_string_lossy().replace('\\', "/");
    // uapSetupCmdLine.bat keeps the environment's JAVA_HOME when it names a real JDK.
    let java_home = java_home(home);
    let java_home_str = java_home.to_string_lossy().replace('\\', "/");
    let classpath = [
        format!("{home_str}/starter.jar"),
        format!("{java_home_str}/lib/tools.jar"),
        format!("{home_str}/ant/lib/ant-launcher.jar"),
        format!("{home_str}/lib/cnytiruces.jar"),
    ]
    .join(";");
    let args = vec![
        "-Dfile.encoding=UTF-8".to_owned(),
        "-Dnc.bs.logging.format=text".to_owned(),
        format!("-Dnc.server.location={home_str}"),
        format!("-Dorg.owasp.esapi.resources={home_str}/ierp/bin/esapi"),
        "-cp".to_owned(),
        classpath.clone(),
        "nc.bs.mw.start.NCStarter".to_owned(),
    ];
    let mut env = BTreeMap::new();
    for (key, value) in [
        ("NC_HOME", home_str.clone()),
        ("JAVA_HOME", java_home_str.clone()),
        ("NC_JAVA_HOME", format!("{home_str}/ufjdk")),
        ("ANT_HOME", format!("{home_str}/ant")),
        ("BIN_HOME", format!("{home_str}/bin")),
        ("TOMCAT_HOME", home_str.clone()),
        ("NC_CLASSPATH", classpath),
        // The plugin's ServerRunConfiguration sets these for its $IDEA_FIELD_…$ placeholders.
        ("FIELD_NC_HOME", home_str.clone()),
        ("IDEA_FIELD_NC_HOME", home_str.clone()),
        ("FIELD_HOTWEBS", DEFAULT_HOTWEBS.to_owned()),
        ("IDEA_FIELD_HOTWEBS", DEFAULT_HOTWEBS.to_owned()),
        ("FIELD_EX_MODULES", String::new()),
        ("IDEA_FIELD_EX_MODULES", String::new()),
    ] {
        env.insert(key.to_owned(), value);
    }
    Ok(FbipLaunch {
        id: "fbip:middleware".into(),
        name: "FBIP 中间件".into(),
        // A plain command: the classpath is explicit, so no module or build is involved.
        // Debug does not launch the starter in debug mode (NCStarter spawns the server JVM
        // as a child) — the server itself listens for JDWP on [`JDWP_PORT`], and the debugger
        // attaches there: `debugAdapter` names the Java debugger and `debugPort` tells the
        // debug action that the JVM is already listening (the platform's run-and-attach path).
        kind: "shell".into(),
        command: java_executable(home),
        args,
        cwd: home_str,
        env,
        debug_adapter: Some("java-debug".into()),
        module: String::new(),
        params: BTreeMap::from([("debugPort".to_owned(), JDWP_PORT.to_string())]),
    })
}

/// The JDWP port NCStarter's server JVM listens on (`-agentlib:jdwp=…address=5005`).
pub const JDWP_PORT: u16 = 5005;

/// The plugin's `ServerDebugAction` launch — one direct debug, the way IDEA runs it:
/// `StartDirectServer` as an `application` configuration whose classpath is the module's
/// (`${classpath}` = the Home libraries "Update Home Classpath" registers plus the project
/// output), so java-debug starts the JVM itself with the debugger attached from the first
/// instruction — no run-then-attach, one session whose Stop is the server. The VM options
/// are `ServerRunConfiguration.getVMParameters`'s template with `uap.hotwebs` a webapp
/// list, not a directory; `shortenCommandLine` shrinks the classpath to a JAR manifest
/// (Java 8 has no `@argfile`), as the plugin's `ShortenCommandLine.MANIFEST`.
pub fn middleware_debug_launch(home: &Path) -> Result<FbipLaunch, String> {
    if !home.is_dir() {
        return Err("请先进行Home配置".into());
    }
    let home_str = home.to_string_lossy().replace('\\', "/");
    let mut args = middleware_vm_args(home, DEFAULT_HOTWEBS, "");
    args.push("-cp".to_owned());
    args.push(CLASSPATH_PLACEHOLDER.to_owned());
    args.push(middleware_main_class(home));
    Ok(jvm_launch(
        "application:fbip:middleware",
        "FBIP 中间件（直接调试）",
        home_str,
        DEFAULT_HOTWEBS.to_owned(),
        java_executable(home),
        args,
    ))
}

/// The webapps the plugin's `ServerRunConfiguration` selects (`hotwebs启动项`, its
/// `ServerConfigurationOptions` default); the middleware launch itself does not pass
/// `uap.hotwebs` — the Home's own configuration decides, as with `startup.bat`.
const DEFAULT_HOTWEBS: &str = "nccloud,fs,fbip";

/// The fat client ("启动FBIP重量端") launch: the same shape, its main class is
/// `nc.starter.test.JStarter`.
pub fn client_launch(home: &Path) -> Result<FbipLaunch, String> {
    if !home.is_dir() {
        return Err("请先进行Home配置".into());
    }
    let home_str = home.to_string_lossy().replace('\\', "/");
    let (ip, port) = client_address(home);
    let mut args = client_vm_args(&ip, &port);
    args.push("-cp".to_owned());
    args.push(CLASSPATH_PLACEHOLDER.to_owned());
    args.push("nc.starter.test.JStarter".to_owned());
    Ok(jvm_launch("application:fbip:client", "FBIP 重量端", home_str, String::new(), java_executable(home), args))
}

/// `RunConfig`'s classpath placeholder: resolved from the configuration's module.
const CLASSPATH_PLACEHOLDER: &str = "${classpath}";

/// A JVM `application` configuration for one of the launches, the plugin's env set
/// included. The ids differ from the old shell configurations on purpose: those were
/// saved by `run.createConfig` and would silently win over the new ones.
fn jvm_launch(id: &str, name: &str, home: String, hotwebs: String, command: String, args: Vec<String>) -> FbipLaunch {
    let mut env = BTreeMap::new();
    env.insert("FIELD_NC_HOME".to_owned(), home.clone());
    env.insert("IDEA_FIELD_NC_HOME".to_owned(), home.clone());
    env.insert("FIELD_EX_MODULES".to_owned(), String::new());
    env.insert("IDEA_FIELD_EX_MODULES".to_owned(), String::new());
    if !hotwebs.is_empty() {
        env.insert("FIELD_HOTWEBS".to_owned(), hotwebs.clone());
        env.insert("IDEA_FIELD_HOTWEBS".to_owned(), hotwebs);
    }
    let mut params = BTreeMap::new();
    // Java 8 (the Home's ufjdk) has no @argfile: the classpath shrinks to a JAR manifest.
    params.insert("shortenCommandLine".to_owned(), "jarmanifest".to_owned());
    // The run configuration's form edits these params and rebuilds the command line from
    // them when saved (jvmTypes.ts's Application fields): without them the form showed no
    // main class or VM options, and saving dropped both. They mirror the arguments exactly.
    let main_class = args.last().cloned().unwrap_or_default();
    let cp_index = args.iter().position(|a| a == "-cp");
    let vm_options = match cp_index {
        Some(i) => args[..i].iter().map(|a| quote_arg(a)).collect::<Vec<_>>().join(" "),
        None => String::new(),
    };
    params.insert("mainClass".to_owned(), main_class);
    params.insert("vmOptions".to_owned(), vm_options);
    params.insert("programArgs".to_owned(), String::new());
    params.insert("classpath".to_owned(), CLASSPATH_PLACEHOLDER.to_owned());
    params.insert("module".to_owned(), ".".to_owned());
    // Keep the resolved launcher (e.g. the Home's ufjdk) when it is not plain `java`.
    if !command.eq_ignore_ascii_case("java") && !command.eq_ignore_ascii_case("java.exe") {
        params.insert("executable".to_owned(), command.clone());
    }
    FbipLaunch {
        id: id.to_owned(),
        name: name.to_owned(),
        kind: "application".to_owned(),
        command,
        args,
        cwd: home,
        env,
        debug_adapter: Some("java-debug".to_owned()),
        module: String::new(),
        params,
    }
}

/// One argument as `formatArgs` writes it for the VM options field: quoted only when it
/// holds whitespace or quote characters (the shell-style quoting `parseArgs` reads back).
fn quote_arg(arg: &str) -> String {
    if arg.is_empty() {
        return "''".to_owned();
    }
    if arg.contains(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | '\\' | '$' | '`')) {
        return format!("'{}'", arg.replace('\'', r"'\''"));
    }
    arg.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home_with_jar() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("middleware")).unwrap();
        std::fs::create_dir_all(dir.path().join("ierp/bin")).unwrap();
        dir
    }

    #[test]
    fn middleware_main_class_defaults_to_tomcat_start() {
        let home = home_with_jar();
        assert_eq!(middleware_main_class(home.path()), "ufmiddle.start.tomcat.StartDirectServer");
    }

    #[test]
    fn middleware_main_class_picks_the_wj_variant_from_core_jar() {
        let home = home_with_jar();
        // A jar whose entry matches the plugin's `wj` probe.
        {
            let mut writer =
                zip::ZipWriter::new(std::fs::File::create(home.path().join("middleware/core.jar")).unwrap());
            let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            writer.start_file("ufmiddle/start/wj/StartDirectServer.class", options).unwrap();
            writer.finish().unwrap();
        }
        assert_eq!(middleware_main_class(home.path()), "ufmiddle.start.wj.StartDirectServer");
    }

    #[test]
    fn middleware_launch_replicates_startup_bat() {
        let home = home_with_jar();

        let launch = middleware_launch(home.path()).unwrap();
        // A plain command, exactly as `startup.bat` starts it: no module, no placeholder
        // classpath — Debug runs it and attaches to the server's own JDWP port.
        assert_eq!(launch.kind, "shell");
        assert_eq!(launch.debug_adapter.as_deref(), Some("java-debug"));
        assert_eq!(launch.params.get("debugPort").map(String::as_str), Some("5005"));
        assert!(launch.command.contains("java"), "{}", launch.command);
        let joined = launch.args.join(" ");
        assert!(!joined.contains("${classpath}"), "{joined}");
        assert!(!joined.contains("uap.hotwebs"), "{joined}");
        assert!(joined.contains("-Dnc.server.location="), "{joined}");
        assert!(joined.contains("-Dnc.bs.logging.format=text"), "{joined}");
        // The four jars `uapSetupCmdLine.bat` puts on NC_CLASSPATH.
        let cp_index = launch.args.iter().position(|a| a == "-cp").expect("-cp present");
        let classpath = &launch.args[cp_index + 1];
        for jar in ["starter.jar", "tools.jar", "ant-launcher.jar", "cnytiruces.jar"] {
            assert!(classpath.contains(jar), "{jar} in {classpath}");
        }
        assert_eq!(launch.args.last().unwrap(), "nc.bs.mw.start.NCStarter");
        // The bat's environment (the plugin's IDEA_FIELD_… set stays for parity).
        assert_eq!(launch.env.get("NC_HOME").map(String::as_str), Some(launch.cwd.as_str()));
        assert_eq!(launch.env.get("IDEA_FIELD_NC_HOME").map(String::as_str), Some(launch.cwd.as_str()));
        assert!(launch.env.get("NC_CLASSPATH").is_some_and(|v| v.contains("starter.jar")));
        assert!(launch.env.get("ANT_HOME").is_some_and(|v| v.ends_with("/ant")));
        assert!(launch.cwd.ends_with(home.path().file_name().unwrap().to_string_lossy().as_ref()));
    }

    #[test]
    fn middleware_debug_launch_is_a_direct_java_application() {
        let home = home_with_jar();
        let launch = middleware_debug_launch(home.path()).unwrap();
        // The plugin's ServerDebugAction shape: java-debug launches the JVM itself.
        assert_eq!(launch.kind, "application");
        assert_eq!(launch.debug_adapter.as_deref(), Some("java-debug"));
        assert!(!launch.params.contains_key("debugPort"), "direct debug must not run-then-attach");
        assert_eq!(launch.params.get("shortenCommandLine").map(String::as_str), Some("jarmanifest"));
        let joined = launch.args.join(" ");
        assert!(joined.contains("-cp ${classpath}"), "{joined}");
        assert!(joined.contains("ufmiddle.start."), "{joined}");
        // uap.hotwebs is a webapp list, never a directory path.
        assert!(joined.contains("-Duap.hotwebs=nccloud,fs,fbip"), "{joined}");
        assert!(!joined.contains("NCStarter"), "{joined}");
        assert_eq!(launch.cwd, home.path().to_string_lossy().replace('\\', "/"));
        // The plugin's ServerRunConfiguration env set.
        assert_eq!(launch.env.get("IDEA_FIELD_NC_HOME").map(String::as_str), Some(launch.cwd.as_str()));
        assert_eq!(launch.env.get("IDEA_FIELD_HOTWEBS").map(String::as_str), Some("nccloud,fs,fbip"));
    }

    #[test]
    fn jvm_launch_fills_the_run_form_params() {
        let home = home_with_jar();
        let launch = middleware_debug_launch(home.path()).unwrap();
        // The form edits these and rebuilds the command line from them on save: they must
        // mirror the arguments, or the form shows no main class and saving drops the VM options.
        assert_eq!(launch.params.get("mainClass").map(String::as_str), Some("ufmiddle.start.tomcat.StartDirectServer"),);
        let vm = launch.params.get("vmOptions").cloned().unwrap_or_default();
        assert!(vm.contains("-Dnc.server.location="), "{vm}");
        assert!(vm.contains("-Duap.hotwebs=nccloud,fs,fbip"), "{vm}");
        assert!(!vm.contains("-cp"), "{vm}");
        assert_eq!(launch.params.get("programArgs").map(String::as_str), Some(""));
        assert_eq!(launch.params.get("classpath").map(String::as_str), Some("${classpath}"));
        assert_eq!(launch.params.get("module").map(String::as_str), Some("."));
        // The resolved launcher survives a save round-trip.
        assert_eq!(launch.params.get("executable").map(String::as_str), Some(launch.command.as_str()));
    }

    #[test]
    fn quote_arg_matches_the_forms_quoting() {
        assert_eq!(quote_arg("-Dnc.runMode=develop"), "-Dnc.runMode=develop");
        assert_eq!(quote_arg(""), "''");
        assert_eq!(quote_arg("-Da=b c"), "'-Da=b c'");
    }

    #[test]
    fn client_launch_reads_the_domain_address() {
        let home = home_with_jar();
        std::fs::write(
            home.path().join("ierp/bin/prop.xml"),
            r#"<?xml version="1.0" encoding="GB2312"?>
<root ClassType="com.yonyou.util.prop.PropInfo">
    <domain>
        <server>
            <http><address>192.168.3.7</address><port>8090</port></http>
        </server>
    </domain>
    <securityDataSource>design</securityDataSource>
</root>"#,
        )
        .unwrap();
        let launch = client_launch(home.path()).unwrap();
        let joined = launch.args.join(" ");
        assert!(joined.contains("-Dnc.jstart.server=192.168.3.7"), "{joined}");
        assert!(joined.contains("-Dnc.jstart.port=8090"), "{joined}");
        assert!(joined.contains("nc.starter.test.JStarter"), "{joined}");
        assert!(!joined.contains("$IDEA_FIELD_"), "{joined}");
    }

    #[test]
    fn client_launch_falls_back_to_loopback() {
        let home = home_with_jar();
        let launch = client_launch(home.path()).unwrap();
        let joined = launch.args.join(" ");
        assert!(joined.contains("-Dnc.jstart.server=127.0.0.1"), "{joined}");
        assert!(joined.contains("-Dnc.jstart.port=80"), "{joined}");
    }
}
