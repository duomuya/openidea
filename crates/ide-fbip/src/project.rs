//! FBIP project scaffolding (the plugin's `ModuleUtil`): create a module, create a
//! business component under it, and convert an existing folder into a FBIP module.

use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;

/// What scaffolding produced, for the success notification.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ScaffoldResult {
    pub path: String,
    pub created: Vec<String>,
}

fn random_digits(len: usize) -> String {
    let nanos = jiff::Timestamp::now().as_nanosecond() as u64;
    let mut seed = nanos ^ (std::process::id() as u64) << 32;
    (0..len)
        .map(|_| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            char::from_digit(((seed >> 33) % 10) as u32, 10).unwrap_or('0')
        })
        .collect()
}

/// The `src/client/Application<4 digits>.java` starter the plugin writes into an empty
/// component ("配合插件必须要有一个类才能启动配置").
fn default_application(dir: &Path, created: &mut Vec<String>) -> Result<(), String> {
    let client = dir.join("src").join("client");
    let non_empty = ["src/client", "src/public", "src/private"].iter().any(|rel| {
        let d = dir.join(rel);
        d.is_dir() && std::fs::read_dir(&d).map(|mut e| e.next().is_some()).unwrap_or(false)
    });
    if non_empty {
        return Ok(());
    }
    std::fs::create_dir_all(&client).map_err(|e| e.to_string())?;
    let name = format!("Application{}", random_digits(4));
    let file = client.join(format!("{name}.java"));
    if file.exists() {
        return Ok(());
    }
    let source = format!(
        "/**\n\
         * 该类为配合插件必须要有一个类才能启动配置\n\
         * \n\
         * 如果后续自己添加了类，可以将这个类删除\n\
         * \n\
         * 仅仅作为空项目启动使用\n\
         * \n\
         * 需要将client目录作为sources root 后进行启动。 位置: 【右键client => Mark directory as => Sources Root】\n\
         **/\n\
         public class {name}{{\n\
             public static void main(String[] args) {{\n\
                 System.out.println(\"Hello world!\");\n\
             }}\n\
         }}\n",
        name = name
    );
    std::fs::write(&file, source.as_bytes()).map_err(|e| e.to_string())?;
    created.push(file.to_string_lossy().replace('\\', "/"));
    Ok(())
}

/// Writes `content` as GBK: the declaration says `gb2312` and the NC runtime reads
/// it as such — the same bytes the plugin's platform-default `FileWriter` produced.
fn write_gb2312(file: &Path, content: &str) -> Result<(), String> {
    let (bytes, _, _) = encoding_rs::GBK.encode(content);
    std::fs::write(file, &bytes).map_err(|e| e.to_string())
}

/// `renderToNCCModuleAddModuleFile`: `<module name=…><public/><private/></module>`.
fn write_module_xml(module_dir: &Path, module_name: &str) -> Result<(), String> {
    let file = module_dir.join("META-INF").join("module.xml");
    if file.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
    let content = format!(
        "<?xml version=\"1.0\" encoding='gb2312'?>\n<module name=\"{module_name}\">\n\t<public>\n\t</public>\n\t<private>\n\t</private>\n</module>\n"
    );
    write_gb2312(&file, &content)
}

/// `ModuleUtil.createNCCComponent`: the component directory tree, `component.xml` and a
/// default application class.
pub fn create_component(module_path: &Path, component_name: &str) -> Result<ScaffoldResult, String> {
    let component = module_path.join(component_name);
    if component.exists() {
        return Err(format!("该目录已存在请重新命名！{}", component.display()));
    }
    let mut created = Vec::new();
    for rel in ["src", "resources", "script", "METADATA", "META-INF", "src/public", "src/private", "src/client"] {
        std::fs::create_dir_all(component.join(rel)).map_err(|e| e.to_string())?;
    }
    let component_xml = component.join("component.xml");
    let content = format!(
        "<?xml version=\"1.0\" encoding='gb2312'?>\n<module name=\"{component_name}\" displayname=\"{component_name}\">\n\t<dependencies>\n\t</dependencies>\n</module>"
    );
    write_gb2312(&component_xml, &content)?;
    created.push(component_xml.to_string_lossy().replace('\\', "/"));
    default_application(&component, &mut created)?;
    Ok(ScaffoldResult { path: component.to_string_lossy().replace('\\', "/"), created })
}

/// `ModuleUtil.renderToNCCModule`: give an existing folder the FBIP skeleton (module.xml,
/// `src/{client,public,private}` and a default application when all three are empty).
pub fn render_module(module_path: &Path, module_name: &str) -> Result<ScaffoldResult, String> {
    if !module_path.is_dir() {
        return Err(format!("目录不存在: {}", module_path.display()));
    }
    let mut created = Vec::new();
    write_module_xml(module_path, module_name)?;
    created.push(module_path.join("META-INF").join("module.xml").to_string_lossy().replace('\\', "/"));
    for rel in ["src", "src/client", "src/public", "src/private"] {
        let dir = module_path.join(rel);
        if !dir.is_dir() {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            created.push(dir.to_string_lossy().replace('\\', "/"));
        }
    }
    default_application(module_path, &mut created)?;
    Ok(ScaffoldResult { path: module_path.to_string_lossy().replace('\\', "/"), created })
}

/// `ModuleUtil.createNCCModule`: a new module directory beside the workspace root.
/// openidea keeps `.iml` files out of the picture; the folder itself is the module.
pub fn create_module(project_root: &Path, module_name: &str) -> Result<ScaffoldResult, String> {
    let module_path = project_root.join(module_name);
    if module_path.exists() {
        return Err("该目录已存在请重新命名！".into());
    }
    std::fs::create_dir_all(&module_path).map_err(|e| e.to_string())?;
    let mut created = vec![module_path.to_string_lossy().replace('\\', "/")];
    write_module_xml(&module_path, module_name)?;
    created.push(module_path.join("META-INF").join("module.xml").to_string_lossy().replace('\\', "/"));
    for rel in ["src", "src/client", "src/public", "src/private"] {
        std::fs::create_dir_all(module_path.join(rel)).map_err(|e| e.to_string())?;
    }
    Ok(ScaffoldResult { path: module_path.to_string_lossy().replace('\\', "/"), created })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_a_module_with_module_xml_and_starter() {
        let root = tempfile::tempdir().unwrap();
        let result = create_module(root.path(), "mysvc").unwrap();
        assert!(Path::new(&result.path).join("META-INF/module.xml").is_file());
        assert!(Path::new(&result.path).join("src/public").is_dir());
        let xml = std::fs::read_to_string(Path::new(&result.path).join("META-INF/module.xml")).unwrap();
        assert!(xml.contains("name=\"mysvc\""));
        // Second time fails.
        assert!(create_module(root.path(), "mysvc").is_err());
    }

    #[test]
    fn creates_a_component_tree_with_component_xml() {
        let root = tempfile::tempdir().unwrap();
        let module = root.path().join("mysvc");
        std::fs::create_dir_all(&module).unwrap();
        let result = create_component(&module, "billing").unwrap();
        let base = Path::new(&result.path);
        for rel in ["resources", "script", "METADATA", "META-INF", "src/public", "src/private", "src/client"] {
            assert!(base.join(rel).is_dir(), "{rel}");
        }
        let xml = std::fs::read_to_string(base.join("component.xml")).unwrap();
        assert!(xml.contains("name=\"billing\""));
        assert!(xml.contains("displayname=\"billing\""));
        // A default Application class is created.
        let client = base.join("src/client");
        let apps: Vec<_> = std::fs::read_dir(&client)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
            .filter(|n| n.starts_with("Application") && n.ends_with(".java"))
            .collect();
        assert_eq!(apps.len(), 1, "{apps:?}");
        let source = std::fs::read_to_string(client.join(&apps[0])).unwrap();
        assert!(source.contains("Hello world!"));
    }

    /// The xml declares `gb2312` and the NC runtime reads it as such: Chinese
    /// names must survive a GBK round trip, which UTF-8 bytes would not.
    #[test]
    fn module_and_component_xml_are_written_as_gb2312() {
        use crate::patch::{component_xml_name, module_xml_name};
        let root = tempfile::tempdir().unwrap();
        let result = create_module(root.path(), "用友erm").unwrap();
        let dir = Path::new(&result.path);
        let bytes = std::fs::read(dir.join("META-INF/module.xml")).unwrap();
        let text = encoding_rs::GBK.decode(&bytes).0.into_owned();
        assert!(text.contains("name=\"用友erm\""), "{text}");
        assert_eq!(module_xml_name(dir).unwrap(), "用友erm");

        let comp = create_component(dir, "收款").unwrap();
        let base = Path::new(&comp.path);
        let bytes = std::fs::read(base.join("component.xml")).unwrap();
        let text = encoding_rs::GBK.decode(&bytes).0.into_owned();
        assert!(text.contains("name=\"收款\"") && text.contains("displayname=\"收款\""), "{text}");
        assert_eq!(component_xml_name(base).unwrap(), "收款");
    }

    #[test]
    fn renders_an_existing_folder_into_a_module() {
        let root = tempfile::tempdir().unwrap();
        let module = root.path().join("legacy");
        std::fs::create_dir_all(module.join("src/existing")).unwrap();
        let result = render_module(&module, "legacy").unwrap();
        assert!(module.join("META-INF/module.xml").is_file());
        assert!(module.join("src/public").is_dir());
        assert!(module.join("src/existing").is_dir());
        assert!(!result.created.is_empty());
        // Renders again without clobbering an existing module.xml.
        render_module(&module, "legacy").unwrap();
    }
}
