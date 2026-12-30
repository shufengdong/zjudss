//! HELICS 源资源树的路径和目录闭包校验。
//!
//! 上游共享目录同时容纳应用案例与可独立运行的原生示例。加载器和发布器
//! 共用根目录判定，避免将原生示例误发布成模板，或将声明的案例排除出校验。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

use super::EngineResourceError;

const MAX_NATIVE_INVENTORY_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Deserialize)]
struct NativeExamples {
    schema_id: String,
    schema_version: u32,
    examples: Vec<NativeExample>,
    #[serde(default)]
    support_dirs: Vec<String>,
    #[serde(default)]
    support_files: Vec<String>,
}

#[derive(Deserialize)]
struct NativeExample {
    case_dir: String,
}

/// 读取可选的原生示例索引，解释共享根中的非应用条目。
/// `catalog.json` 仍是应用案例和快照身份的唯一来源。旧资源树或已冻结副本
/// 没有 `examples.json` 时按原来的精确目录闭包校验。登记路径逐段检查，
/// 只记录其根级目录/文件名，避免遍历与冻结无关的开发资产。
fn native_inventory_roots(root: &Path) -> Result<BTreeSet<String>, EngineResourceError> {
    match fs::symlink_metadata(root.join("examples.json")) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(error) => return Err(EngineResourceError::io(error)),
        Ok(_) => {}
    }
    let bytes = super::tree::read_safe_bounded(root, "examples.json", MAX_NATIVE_INVENTORY_BYTES)?;
    let inventory: NativeExamples = serde_json::from_slice(&bytes).map_err(|error| {
        EngineResourceError::new("helics_catalog_invalid", format!("examples.json: {error}"))
    })?;
    if inventory.schema_id != "psa-helics.examples" || inventory.schema_version != 1 {
        return Err(EngineResourceError::new(
            "helics_catalog_invalid",
            "examples.json schema 不匹配",
        ));
    }
    let mut roots = BTreeSet::from(["examples.json".to_owned()]);
    for path in inventory
        .examples
        .iter()
        .map(|example| &example.case_dir)
        .chain(&inventory.support_dirs)
    {
        validate_relative(path)?;
        super::tree::safe_directory(root, path)?;
        roots.insert(path.split('/').next().expect("非空相对路径").to_owned());
    }
    for path in &inventory.support_files {
        validate_relative(path)?;
        super::tree::safe_file(root, path)?;
        roots.insert(path.split('/').next().expect("非空相对路径").to_owned());
    }
    Ok(roots)
}

/// 加载和发布共同使用的根目录合同：识别共享资源，但验证每个已登记应用案例目录。
pub(super) fn verify_catalog_root(
    root: &Path,
    declared: &BTreeSet<&str>,
) -> Result<(), EngineResourceError> {
    let native_roots = native_inventory_roots(root)?;
    let mut discovered = BTreeSet::new();
    for entry in fs::read_dir(root).map_err(EngineResourceError::io)? {
        let entry = entry.map_err(EngineResourceError::io)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "docs" || name == "catalog.json" || name == "README.md" {
            continue;
        }
        if native_roots.contains(&name) && !declared.contains(name.as_str()) {
            continue;
        }
        if !entry.file_type().map_err(EngineResourceError::io)?.is_dir() {
            return Err(EngineResourceError::new(
                "helics_catalog_invalid",
                format!("发布根出现未声明文件：{name}"),
            ));
        }
        discovered.insert(name);
    }
    if discovered != declared.iter().map(|value| (*value).to_owned()).collect() {
        return Err(EngineResourceError::new(
            "helics_catalog_invalid",
            format!("catalog 与实际案例目录不一致：catalog={declared:?} actual={discovered:?}"),
        ));
    }
    Ok(())
}

/// 枚举一个应用案例实际拥有的全部普通文件，供 manifest 文件闭包比对。
/// 路径以 case root 为基准，任何特殊文件或符号链接均拒绝。
pub(super) fn collect_relative(
    root: &Path,
    directory: &Path,
    files: &mut BTreeSet<String>,
) -> Result<(), EngineResourceError> {
    for entry in fs::read_dir(directory).map_err(EngineResourceError::io)? {
        let entry = entry.map_err(EngineResourceError::io)?;
        let file_type = entry.file_type().map_err(EngineResourceError::io)?;
        let path = entry.path();
        if file_type.is_dir() {
            collect_relative(root, &path, files)?;
        } else if file_type.is_file() {
            let relative = path
                .strip_prefix(root)
                .map_err(|error| {
                    EngineResourceError::new("helics_path_invalid", error.to_string())
                })?
                .to_string_lossy()
                .replace('\\', "/");
            files.insert(relative);
        } else {
            return Err(EngineResourceError::new(
                "helics_path_invalid",
                format!("资源树只允许普通文件/目录：{}", path.display()),
            ));
        }
    }
    Ok(())
}

/// 解析已声明的相对路径，并确认规范化之后仍位于对应资源根内。
pub(super) fn safe_join(root: &Path, relative: &str) -> Result<PathBuf, EngineResourceError> {
    validate_relative(relative)?;
    let path = root.join(relative);
    let canonical = path.canonicalize().map_err(|error| {
        EngineResourceError::new(
            "helics_path_invalid",
            format!("{} 不可用：{error}", path.display()),
        )
    })?;
    let canonical_root = root
        .canonicalize()
        .map_err(|error| EngineResourceError::new("helics_path_invalid", error.to_string()))?;
    if !canonical.starts_with(&canonical_root) {
        return Err(EngineResourceError::new(
            "helics_path_invalid",
            format!("{relative} 逃逸资源根"),
        ));
    }
    Ok(canonical)
}

/// HELICS 清单约定使用正斜杠的非空相对路径，并保留其稳定路径诊断。
pub(super) fn validate_relative(path: &str) -> Result<(), EngineResourceError> {
    if path.is_empty() || path.contains('\\') || Path::new(path).is_absolute() {
        return Err(EngineResourceError::new(
            "helics_path_invalid",
            format!("非法相对路径：{path}"),
        ));
    }
    for component in Path::new(path).components() {
        if !matches!(component, Component::Normal(_)) {
            return Err(EngineResourceError::new(
                "helics_path_invalid",
                format!("非法相对路径：{path}"),
            ));
        }
    }
    Ok(())
}
