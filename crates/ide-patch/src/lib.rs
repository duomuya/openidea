//! Yonyou FBIP 8.2 / iDOC (电子会计档案) patch export.
//!
//! The rules mirror the IntelliJ plugin `fbip_patch`: a service/module map decides which
//! deployed services a source module belongs to, Java files are mapped to the `.class`
//! files their build produced, and resources are copied under `WEB-INF/classes` (war) or
//! `BOOT-INF/classes` (Spring Boot executable jar). The output is a zip the customer
//! unzips over the deployed application.

use serde::{Deserialize, Serialize};
use specta::Type;

pub mod archive;
pub mod auth;
pub mod charset;
pub mod collect;
pub mod decompile;
pub mod detect;
pub mod fbip;
pub mod frontend;
pub mod idoc;
pub mod lang;
pub mod name;
pub mod ncc;
pub mod patch_list;
pub mod search;
pub mod smart_paste;
pub mod sources;
pub mod springboot;
pub mod tool_package;

/// Which export the user invoked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PatchKind {
    Idoc,
    Fbip,
    Sources,
}

/// Deployed directory layout: war (`{svc}/WEB-INF`) or Spring Boot jar (`{svc}/BOOT-INF`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PatchFormat {
    #[default]
    War,
    SpringBoot,
}

/// What the dialog's search matches: file names or text inside text files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum SearchMode {
    Name,
    Content,
}

/// How a selected file is handled, for the dialog's status column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum RowStatus {
    /// Mapped to compiled classes found in the build output.
    Present,
    /// A Java source whose class file is missing (the project needs a build).
    Missing,
    /// A Java source outside any recognised project / module.
    Unmapped,
    /// Copied as is (resources and other files, or files of a project type without classes).
    Copy,
    /// Not inside a multi-module Maven project.
    NotProject,
}

/// One row of the export dialog's file table.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PatchRow {
    /// Absolute source path.
    pub path: String,
    pub file_name: String,
    pub module: String,
    /// Deployed service names, one entry per copy in the patch.
    pub services: Vec<String>,
    /// The service mapping came from a shared module (`idoc-core`).
    pub shared: bool,
    /// Primary target in the patch (`{svc}/WEB-INF/classes/...`), shown to the user.
    pub target_path: String,
    pub status: RowStatus,
    /// Extra detail, e.g. the number of anonymous classes.
    pub detail: String,
    /// Files outside the project are listed but cannot be exported.
    pub applicable: bool,
}

/// The dialog's first look at the selection.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PatchPlan {
    pub kind: PatchKind,
    pub rows: Vec<PatchRow>,
    /// Files dropped while expanding folders (build output, VCS metadata).
    pub excluded: usize,
}

/// Patch name fields. The date part is generated when the export runs.
#[derive(Clone, Debug, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PatchNameInput {
    pub version: String,
    pub jira: String,
    pub remark: String,
    pub developer: String,
}

/// Tool-type patch package metadata (`packmetadata.xml`).
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ToolPackageMeta {
    pub patch_type: String,
    pub priority: String,
    pub provider: String,
    pub department: String,
}

impl Default for ToolPackageMeta {
    fn default() -> Self {
        Self {
            patch_type: "BUG修复补丁".to_owned(),
            priority: "高危补丁".to_owned(),
            provider: String::new(),
            department: "1".to_owned(),
        }
    }
}

/// What the dialog asks the backend to export.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PatchExportRequest {
    pub kind: PatchKind,
    /// Selected source paths (after the user unchecked rows).
    pub paths: Vec<String>,
    pub export_dir: String,
    pub name: PatchNameInput,
    #[serde(default)]
    pub format: PatchFormat,
    /// iDOC / FBIP: also write the `.java` source next to its `.class`.
    #[serde(default)]
    pub include_sources: bool,
    /// Sources export: the zip's file name, without `.zip`.
    #[serde(default)]
    pub zip_name: String,
    /// iDOC: create empty `lib` directories for these services.
    #[serde(default)]
    pub lib_services: Vec<String>,
    /// iDOC: create the front-end patch folder beside the zip.
    #[serde(default)]
    pub create_frontend_folder: bool,
    /// iDOC: also write the FBIP tool-type package (directory + zip).
    #[serde(default)]
    pub tool_package: Option<ToolPackageMeta>,
}

/// Where the export landed.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PatchExportResult {
    /// The zip written (for a tool package, the package's zip).
    pub zip_path: String,
    /// Files placed in the patch (plus empty lib directories for iDOC).
    pub file_count: usize,
    /// Java sources skipped because no class file was found.
    pub missing_class_count: usize,
    /// The tool package directory, when one was written.
    pub package_dir: Option<String>,
    /// The front-end patch folder, when one was created.
    pub frontend_folder: Option<String>,
    /// The generated patch name.
    pub patch_name: String,
}

/// A file to place in the patch: where it comes from and its path inside the zip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportFile {
    pub source: std::path::PathBuf,
    pub target: String,
    pub class_file: bool,
}

impl ExportFile {
    pub fn new(source: impl Into<std::path::PathBuf>, target: impl Into<String>, class_file: bool) -> Self {
        Self { source: source.into(), target: target.into(), class_file }
    }
}

/// Text after the first occurrence of `marker` (with `marker` starting at a path boundary).
pub(crate) fn after<'a>(path: &'a str, marker: &str) -> Option<&'a str> {
    let index = path.find(marker)?;
    if index > 0 { Some(&path[index + marker.len()..]) } else { None }
}
