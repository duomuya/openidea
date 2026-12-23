//! YonBuilder / FBIP developer studio commands (`ide-fbip`): Home configuration, NCC patch
//! export, project scaffolding, copy-to-Home actions, the classpath rescan and the
//! middleware / client launches.

use super::blocking;
use crate::Host;
use ide_command::command;
use ide_core::settings::ProjectLibrary;
use ide_core::{IdeError, IdeResult, IpcPath};
use ide_fbip::classpath::HomeLibrary;
use ide_fbip::copy::CopyResult;
use ide_fbip::home::{DataSourceMeta, DatabaseDriverInfo, HomeProp};
use ide_fbip::patch::{NccPatchRequest, NccPatchResult, PatchPlanRow};
use ide_fbip::project::ScaffoldResult;
use ide_fbip::run::FbipLaunch;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The Home plus everything the dialog shows beside it.
#[derive(Clone, Debug, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FbipHome {
    /// `home/ierp/bin/prop.xml` exists (the plugin disables the datasource controls else).
    pub valid: bool,
    pub prop: HomeProp,
    pub drivers: Vec<DatabaseDriverInfo>,
    /// `hotwebs/{nccloud,fbip}/WEB-INF/extend/yyconfig/modules` exists.
    pub has_yyconfig: bool,
}

/// Reads `prop.xml` / `dbdriverset.xml` for the Home config dialog.
#[command(trust = outside_restricted)]
pub async fn fbip_home_load(home: String) -> IdeResult<FbipHome> {
    blocking(move || {
        let path = PathBuf::from(home.trim());
        let valid = path.join("ierp").join("bin").join("prop.xml").is_file();
        let prop =
            if valid { ide_fbip::home::load_prop(&path).map_err(IdeError::invalid)? } else { HomeProp::default() };
        let drivers = ide_fbip::home::load_drivers(&path).unwrap_or_default();
        Ok(FbipHome { valid, prop, drivers, has_yyconfig: ide_fbip::copy::has_yyconfig(&path) })
    })
    .await
}

/// Writes the datasource list and the security datasource back into `prop.xml`.
#[command(trust = trusted)]
pub async fn fbip_home_save(
    home: String,
    datasources: Vec<DataSourceMeta>,
    security_data_source: String,
) -> IdeResult<()> {
    blocking(move || {
        ide_fbip::home::save_datasources(Path::new(home.trim()), &datasources, security_data_source.trim())
            .map_err(IdeError::invalid)
    })
    .await
}

/// `TestConnectListener`: registers a JDBC driver profile from the home's `dbdriverset`
/// entry and connects with the datasource's URL, returning the server version.
#[command(trust = trusted)]
pub async fn fbip_home_test_connection(
    host: &Host,
    window: &str,
    home: String,
    meta: DataSourceMeta,
) -> IdeResult<String> {
    let project = host.project(window)?;
    let db = project.db.clone();
    let home = PathBuf::from(home.trim());
    let database_type = meta.database_type.clone();
    let driver_class = meta.driver_class.clone();
    let database_type2 = database_type.clone();
    let driver_class2 = driver_class.clone();
    let url = meta.database_url.clone();
    let user = meta.user.clone();
    let password = meta.password.clone();
    let name = meta.name.clone();
    let (jars, url_template) = blocking(move || {
        let drivers = ide_fbip::home::load_drivers(&home).map_err(IdeError::invalid)?;
        let entry = drivers
            .iter()
            .find(|d| d.database_type == database_type || d.display() == database_type)
            .ok_or_else(|| IdeError::invalid(format!("dbdriverset.xml 中没有类型 {database_type}")))?;
        let info = entry
            .drivers
            .iter()
            .find(|d| d.driver_class == driver_class)
            .or_else(|| entry.drivers.first())
            .ok_or_else(|| IdeError::invalid(format!("{database_type} 没有可用的驱动")))?;
        Ok((resolve_driver_jars(&home, &info.driver_lib), info.driver_url.clone()))
    })
    .await?;
    if jars.is_empty() {
        return Err(IdeError::missing_tool(format!(
            "驱动 jar 不存在: {}（期望在 home/driver 或 home/lib 下）",
            url_template
        )));
    }

    let driver = ide_db::DbJdbcDriver {
        id: format!("fbip-{}", database_type2.replace(|c: char| !c.is_ascii_alphanumeric(), "_")),
        name: database_type2,
        vendor: None,
        jars,
        class_name: driver_class2,
        url_template,
    };
    db.save_jdbc_driver(driver.clone())?;

    let mut source = ide_db::DataSource::default();
    source.driver = ide_db::DbDriver::Jdbc;
    source.jdbc_driver = driver.id;
    source.url_only = true;
    source.url = url;
    source.user = user;
    source.name = name;
    db.test(&source, Some(password), None).await
}

/// The driver jars of a `driverLib` entry: `driver/…` under the home, `path/…` under
/// `home/driver`, falling back to `home/lib` and the home itself (the plugin's
/// `TestConnectListener` resolution), plus the Oracle `orai18n` jars.
fn resolve_driver_jars(home: &Path, driver_lib: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |candidate: PathBuf| {
        if candidate.is_file() {
            let text = candidate.to_string_lossy().replace('\\', "/");
            if !out.contains(&text) {
                out.push(text);
            }
        }
    };
    for part in driver_lib.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let candidate = Path::new(part);
        if candidate.is_absolute() {
            push(candidate.to_path_buf());
            continue;
        }
        if part.starts_with("driver") {
            push(home.join(part));
        } else if part.contains('/') {
            push(home.join("driver").join(part));
            push(home.join("lib").join(part));
            push(home.join(part));
        } else {
            push(home.join("lib").join(part));
            push(home.join(part));
        }
    }
    out
}

/// The dialog's file table for the selection (module + display path per file).
#[command(trust = outside_restricted)]
pub async fn fbip_patch_plan(paths: Vec<IpcPath>) -> IdeResult<Vec<PatchPlanRow>> {
    let paths: Vec<String> = paths.into_iter().map(|p| p.to_string_lossy().replace('\\', "/")).collect();
    blocking(move || Ok(ide_fbip::patch::plan(&paths))).await
}

/// Writes the NCC patch zip to the export directory.
#[command(trust = trusted)]
pub async fn fbip_patch_export(
    host: &Host,
    window: &str,
    home: String,
    request: NccPatchRequest,
) -> IdeResult<NccPatchResult> {
    let project = host.project(window)?;
    let root = project.root.clone();
    let home = PathBuf::from(home.trim());
    blocking(move || {
        let is_ncchome = home.join("hotwebs").join("nccloud").is_dir();
        ide_fbip::patch::export(&request, &root, is_ncchome).map_err(IdeError::invalid)
    })
    .await
}

/// `ModuleUtil.createNCCModule`: a new FBIP module directory under the project root.
#[command(trust = trusted)]
pub async fn fbip_create_module(host: &Host, window: &str, module_name: String) -> IdeResult<ScaffoldResult> {
    let project = host.project(window)?;
    let root = project.root.clone();
    blocking(move || ide_fbip::project::create_module(&root, module_name.trim()).map_err(IdeError::invalid)).await
}

/// `ModuleUtil.createNCCComponent`: the component tree under a module.
#[command(trust = trusted)]
pub async fn fbip_create_component(module_path: String, component_name: String) -> IdeResult<ScaffoldResult> {
    blocking(move || {
        ide_fbip::project::create_component(Path::new(module_path.trim()), component_name.trim())
            .map_err(IdeError::invalid)
    })
    .await
}

/// `ModuleUtil.renderToNCCModule`: give an existing folder the FBIP skeleton.
#[command(trust = trusted)]
pub async fn fbip_render_module(module_path: String, module_name: String) -> IdeResult<ScaffoldResult> {
    blocking(move || {
        ide_fbip::project::render_module(Path::new(module_path.trim()), module_name.trim()).map_err(IdeError::invalid)
    })
    .await
}

/// `CopyYyconfigAndUpmToHomeAction`: yyconfig → `hotwebs/nccloud/WEB-INF/extend`,
/// `*.upm` / `*.rest` → `home/modules/<module>/META-INF`.
#[command(trust = trusted)]
pub async fn fbip_copy_yyconfig(home: String, paths: Vec<IpcPath>) -> IdeResult<CopyResult> {
    let paths: Vec<String> = paths.into_iter().map(|p| p.to_string_lossy().replace('\\', "/")).collect();
    let home = PathBuf::from(home.trim());
    blocking(move || ide_fbip::copy::copy_yyconfig_and_meta(&home, &paths).map_err(IdeError::invalid)).await
}

/// `CopyResourcesToHomeAction`: every `resources` folder → `home/resources`.
#[command(trust = trusted)]
pub async fn fbip_copy_resources(home: String, paths: Vec<IpcPath>) -> IdeResult<CopyResult> {
    let paths: Vec<String> = paths.into_iter().map(|p| p.to_string_lossy().replace('\\', "/")).collect();
    let home = PathBuf::from(home.trim());
    blocking(move || ide_fbip::copy::copy_resources(&home, &paths).map_err(IdeError::invalid)).await
}

/// `UpdataClassesAction`: rescans the home's jars into the project's library list. The
/// groups are written as Project Structure libraries (`{name, classes, …}`) — the shape
/// jdtls' `referencedLibraries` and the Project view's External Libraries read — through
/// `settings_set`, so the change is announced and the running language servers
/// reconfigure. Libraries the user configured by hand keep their place; what the previous
/// run wrote (tracked in `fbip.homeLibraryNames`) is replaced.
#[command(trust = trusted)]
pub async fn fbip_update_classpath(host: &Arc<Host>, window: &str, home: String) -> IdeResult<Vec<HomeLibrary>> {
    let _project = host.project(window)?;
    let home = PathBuf::from(home.trim());
    let libraries = blocking(move || Ok(ide_fbip::classpath::home_libraries(&home))).await?;
    let current = super::project::settings_get(host, window).await;
    let names: Vec<String> = libraries.iter().map(|l| l.name.clone()).collect();
    let mut merged: Vec<ProjectLibrary> = current
        .project_structure
        .libraries
        .into_iter()
        .filter(|l| !names.contains(&l.name) && !current.fbip.home_library_names.contains(&l.name))
        .collect();
    merged.extend(libraries.iter().map(|l| ProjectLibrary {
        name: l.name.clone(),
        classes: l.entries.clone(),
        sources: Vec::new(),
        javadocs: Vec::new(),
        scope: Default::default(),
    }));
    let marker = serde_json::to_string(&names).map_err(|e| IdeError::internal(e.to_string()))?;
    let value = serde_json::to_string(&merged).map_err(|e| IdeError::internal(e.to_string()))?;
    // The marker first: the last event is the library list the UI and jdtls react to.
    super::project::settings_set(
        host,
        window,
        ide_workspace::settings::SettingsScope::Project,
        "fbip.homeLibraryNames".into(),
        marker,
    )
    .await?;
    super::project::settings_set(
        host,
        window,
        ide_workspace::settings::SettingsScope::Project,
        "projectStructure.libraries".into(),
        value,
    )
    .await?;
    Ok(libraries)
}

/// `ModuleUtil.renderToNCCModule` on the project root: give the open project the FBIP
/// skeleton (`META-INF/module.xml`, `src/{client,public,private}`, a default application
/// when they are all empty) so it becomes an FBIP project.
#[command(trust = trusted)]
pub async fn fbip_convert_project(host: &Host, window: &str) -> IdeResult<ScaffoldResult> {
    let project = host.project(window)?;
    let root = project.root.clone();
    blocking(move || {
        let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        ide_fbip::project::render_module(&root, &name).map_err(IdeError::invalid)
    })
    .await
}

/// The middleware or client launch for the Run tool window (`kind`: `server` |
/// `server-debug` | `client`): `server` replicates `startup.bat` (NCStarter, Debug
/// attaches to its JDWP port), `server-debug` is the plugin's direct StartDirectServer
/// debug launch java-debug starts with the debugger attached.
#[command(trust = outside_restricted)]
pub async fn fbip_launch(host: &Host, window: &str, kind: String, home: String) -> IdeResult<ide_run::RunConfig> {
    let project = host.project(window)?;
    let root = project.root.clone();
    let home = PathBuf::from(home.trim());
    let launch: FbipLaunch = blocking(move || {
        match kind.as_str() {
            "client" => ide_fbip::run::client_launch(&home),
            "server-debug" => ide_fbip::run::middleware_debug_launch(&home),
            _ => ide_fbip::run::middleware_launch(&home),
        }
        .map_err(IdeError::invalid)
    })
    .await?;
    // A JVM `application`: Run starts it, Debug attaches java-debug, and the arguments
    // stay editable in Edit Configurations. No build before launch — the server needs
    // the Home's classes, not a project compile.
    Ok(ide_run::RunConfig {
        id: launch.id,
        name: launch.name,
        kind: launch.kind,
        command: launch.command,
        args: launch.args,
        cwd: Some(IpcPath::from(launch.cwd)),
        env: launch.env,
        detected: false,
        is_test: false,
        debug_adapter: launch.debug_adapter,
        allow_parallel: false,
        extras: ide_run::RunExtras {
            module: Some(launch.module),
            params: launch.params,
            build_policy: Some(ide_run::BuildPolicy::NoBuild),
            ..Default::default()
        },
    })
}

/// Polls the middleware's login page until it answers, so a launch can report
/// "ready" — NC takes several minutes to finish starting, and the user was
/// testing the URL while Tomcat was still initializing.
#[command(trust = outside_restricted)]
pub async fn fbip_wait_server(port: u16, timeout_secs: u64) -> IdeResult<bool> {
    blocking(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
        while std::time::Instant::now() < deadline {
            if fbip_login_ok(port) {
                return Ok(true);
            }
            std::thread::sleep(std::time::Duration::from_millis(1500));
        }
        Ok(false)
    })
    .await
}

/// One GET on the loopback; true only for a 200 on the FBIP login page, so a
/// listening Tomcat whose webapp failed to deploy is not called ready.
fn fbip_login_ok(port: u16) -> bool {
    use std::io::{Read, Write};
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(3)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
    if stream
        .write_all(b"GET /fbip/resources/uap/rbac/login/main/index.html HTTP/1.0\r\nHost: 127.0.0.1\r\n\r\n")
        .is_err()
    {
        return false;
    }
    let mut buf = [0u8; 32];
    match stream.read(&mut buf) {
        Ok(n) => buf[..n].starts_with(b"HTTP/1.") && buf[..n].windows(3).any(|w| w == b"200"),
        Err(_) => false,
    }
}

/// Polls a loopback port until a connection is accepted (TCP only), so a launch can wait
/// for the middleware's JDWP agent before attaching the debugger.
#[command(trust = outside_restricted)]
pub async fn fbip_wait_port(port: u16, timeout_secs: u64) -> IdeResult<bool> {
    blocking(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
        while std::time::Instant::now() < deadline {
            let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
            if std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(2)).is_ok() {
                return Ok(true);
            }
            std::thread::sleep(std::time::Duration::from_millis(1000));
        }
        Ok(false)
    })
    .await
}

ide_command::domain!(
    fbip:
    fbip_home_load,
    fbip_home_save,
    fbip_home_test_connection,
    fbip_patch_plan,
    fbip_patch_export,
    fbip_create_module,
    fbip_create_component,
    fbip_render_module,
    fbip_copy_yyconfig,
    fbip_copy_resources,
    fbip_update_classpath,
    fbip_convert_project,
    fbip_launch,
    fbip_wait_server,
    fbip_wait_port
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_driver_jars_like_the_plugin() {
        let home = tempfile::tempdir().unwrap();
        for rel in ["driver/mysql8/mysql.jar", "lib/postgresql.jar", "oracle/ojdbc.jar"] {
            let path = home.path().join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"x").unwrap();
        }
        // `path/…` resolves under home/driver first, then home/lib, then the home itself.
        let jars = resolve_driver_jars(home.path(), "mysql8/mysql.jar");
        assert_eq!(jars.len(), 1);
        assert!(jars[0].ends_with("driver/mysql8/mysql.jar"), "{jars:?}");
        // A bare name falls back to home/lib.
        let jars = resolve_driver_jars(home.path(), "postgresql.jar");
        assert!(jars[0].ends_with("lib/postgresql.jar"), "{jars:?}");
        // An absolute path is taken as is.
        let abs = home.path().join("oracle/ojdbc.jar");
        let jars = resolve_driver_jars(home.path(), &abs.to_string_lossy());
        assert_eq!(jars.len(), 1);
        // Missing files are skipped.
        assert!(resolve_driver_jars(home.path(), "nope/missing.jar").is_empty());
    }
}
