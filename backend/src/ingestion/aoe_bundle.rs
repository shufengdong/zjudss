//! AOE 策略包（`psa.aoe.strategy.bundle.v1|v2`）的结构、路径和内容校验。
//!
//! 本模块只做发布前可确定的结构校验：manifest、路径、哈希、points 必需列/别名/command/delay、
//! 模型七列/块结构以及 PSA 同步策略的事件零超时。表达式语义、设备所有权、端口/相别和限幅仍由
//! 引擎判断，保证不可变资源不会以明显损坏的形态进入数据库。

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::{ExtractedTree, IngestionFormatError, safe_relative};

/// 当前引擎公开的 AOE 策略政策版本。
pub const AOE_STRATEGY_POLICY_VERSION: u64 = 1;
/// 引擎允许的模型文件/模型数量上限。
pub const AOE_STRATEGY_MAX_MODELS: usize = 64;
/// 点表 alias 的字节上限。
pub const AOE_STRATEGY_MAX_ALIAS_BYTES: usize = 128;

const V1_SCHEMA: &str = "psa.aoe.strategy.bundle.v1";
const V2_SCHEMA: &str = "psa.aoe.strategy.bundle.v2";
const REQUIRED_POINTS_HEADER: &[&str] = &["kind", "element"];
const POINT_KINDS: &[&str] = &[
    "bus_vmag",
    "bus_vang_deg",
    "branch_p",
    "branch_q",
    "branch_i",
    "branch_p_loss",
    "branch_q_loss",
    "load_p",
    "load_q",
    "generator_p",
    "generator_q",
    "ibr_p",
    "ibr_q",
    "source_p",
    "source_q",
    "storage_p",
    "storage_soc",
    "capacitor_states",
    "regulator_tap",
    "switch_state",
    "line_state",
    "ibr_p_cmd",
    "ibr_q_cmd",
    "storage_p_cmd",
];
const WRITABLE_POINT_KINDS: &[&str] = &[
    "capacitor_states",
    "regulator_tap",
    "switch_state",
    "line_state",
    "ibr_p_cmd",
    "ibr_q_cmd",
    "storage_p_cmd",
];
const POINT_PHASES: &[&str] = &[
    "avg", "max", "total", "all", "a", "b", "c", "n", "1", "2", "3",
];
const RESERVED_ALIAS_SUFFIXES: &[&str] = &["_dt", "_ddt", "_err", "_pub_t", "_pub_v"];

#[derive(Debug, Clone, PartialEq, Eq)]
/// 策略包中一个已校验文件的稳定身份。
pub struct AoeBundleFile {
    pub path: String,
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
/// 已通过结构校验、尚未发布为不可变资源的策略包。
pub struct ValidatedAoeBundle {
    /// `manifest.json` 所在的相对目录；空字符串表示包根。
    pub root_prefix: String,
    pub manifest_schema: String,
    pub policy_version: u64,
    pub manifest_sha256: String,
    pub models: Vec<AoeBundleFile>,
    pub points: AoeBundleFile,
    pub case: AoeBundleFile,
    pub files: Vec<AoeBundleFile>,
    /// 由 manifest 身份、有序模型、points/case 哈希组成的规范摘要。
    pub content_hash: String,
    pub total_bytes: u64,
}

/// 校验并返回策略包身份；不读取或修改工作树。
pub fn validate_aoe_bundle(
    tree: &ExtractedTree,
) -> Result<ValidatedAoeBundle, IngestionFormatError> {
    let manifest_path = locate_manifest(tree)?;
    let root_prefix = manifest_path
        .strip_suffix("manifest.json")
        .unwrap_or_default()
        .trim_end_matches('/')
        .to_string();
    if !root_prefix.is_empty() {
        safe_relative(&root_prefix)?;
    }
    let manifest_bytes = std::fs::read(&tree.files[&manifest_path].path)
        .map_err(|error| IngestionFormatError::io("strategy_manifest_read_failed", error))?;
    let manifest: Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|error| strategy_error("strategy_manifest_invalid", error.to_string()))?;
    let manifest = manifest
        .as_object()
        .ok_or_else(|| strategy_error("strategy_manifest_invalid", "manifest 必须是 JSON 对象"))?;
    let schema = required_string(manifest, "schema")?;
    let policy_version = manifest
        .get("policy_version")
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            strategy_error("strategy_manifest_invalid", "manifest 缺少 policy_version")
        })?;
    if policy_version != AOE_STRATEGY_POLICY_VERSION {
        return Err(strategy_error(
            "strategy_manifest_invalid",
            format!("不支持的 policy_version: {policy_version}"),
        ));
    }
    let declared = match schema {
        V1_SCHEMA => declared_v1(manifest)?,
        V2_SCHEMA => declared_v2(manifest)?,
        other => {
            return Err(strategy_error(
                "strategy_manifest_invalid",
                format!("不支持的策略包 schema: {other}"),
            ));
        }
    };
    let mut seen = BTreeSet::new();
    let mut files = Vec::with_capacity(declared.len());
    for (role, path, declared_sha) in &declared {
        let path = safe_relative(path)?;
        if !seen.insert(path.clone()) {
            return Err(strategy_error(
                "strategy_bundle_invalid",
                format!("重复声明文件: {path}"),
            ));
        }
        let tree_path = if root_prefix.is_empty() {
            path.clone()
        } else {
            format!("{root_prefix}/{path}")
        };
        let file = tree.files.get(&tree_path).ok_or_else(|| {
            strategy_error(
                "strategy_bundle_missing",
                format!("manifest 声明的文件不存在: {path}"),
            )
        })?;
        let declared_sha = declared_sha.to_ascii_lowercase();
        if !is_sha256(&declared_sha) {
            return Err(strategy_error(
                "strategy_manifest_invalid",
                format!("{path} 的 sha256 格式无效"),
            ));
        }
        if file.sha256.to_ascii_lowercase() != declared_sha {
            return Err(strategy_error(
                "strategy_hash_mismatch",
                format!("{path} 的内容哈希与 manifest 不一致"),
            ));
        }
        files.push(AoeBundleFile {
            path: path.clone(),
            sha256: declared_sha,
            size_bytes: file.size_bytes,
        });
        let _ = role;
    }
    let declared_paths: BTreeSet<_> = files.iter().map(|file| file.path.as_str()).collect();
    for path in tree.files.keys() {
        let relative = if root_prefix.is_empty() {
            path.as_str()
        } else {
            path.strip_prefix(&format!("{root_prefix}/"))
                .unwrap_or(path)
        };
        if relative == "manifest.json" || declared_paths.contains(relative) {
            continue;
        }
        return Err(strategy_error(
            "strategy_bundle_invalid",
            format!("策略包包含未声明文件: {relative}"),
        ));
    }
    let mut models = Vec::new();
    let mut points = None;
    let mut case = None;
    for (role, file) in declared.iter().zip(&files) {
        match role.0.as_str() {
            "model" => models.push(file.clone()),
            "points" => points = Some(file.clone()),
            "case" => case = Some(file.clone()),
            _ => unreachable!("declared role is fixed"),
        }
    }
    if models.is_empty() {
        return Err(strategy_error(
            "strategy_manifest_invalid",
            "策略包至少需要一个模型文件",
        ));
    }
    if models.len() > AOE_STRATEGY_MAX_MODELS {
        return Err(strategy_error(
            "strategy_limit_exceeded",
            format!("模型文件数超过 {AOE_STRATEGY_MAX_MODELS}"),
        ));
    }
    let points = points
        .ok_or_else(|| strategy_error("strategy_manifest_invalid", "策略包缺少 points.csv"))?;
    let case =
        case.ok_or_else(|| strategy_error("strategy_manifest_invalid", "策略包缺少 case.json"))?;
    validate_points(tree, &root_prefix, &points)?;
    validate_models(tree, &root_prefix, &models)?;
    let total_bytes = manifest_bytes.len() as u64
        + files
            .iter()
            .try_fold(0_u64, |total, file| total.checked_add(file.size_bytes))
            .ok_or_else(|| strategy_error("strategy_limit_exceeded", "策略包大小溢出"))?;
    let content_hash = content_hash(schema, &models, &points, &case)?;
    Ok(ValidatedAoeBundle {
        root_prefix,
        manifest_schema: schema.to_string(),
        policy_version,
        manifest_sha256: hex::encode(Sha256::digest(&manifest_bytes)),
        models,
        points,
        case,
        files,
        content_hash,
        total_bytes,
    })
}

/// 只读取 manifest 的 schema；用于上传归档分类，不替代完整校验。
pub fn is_aoe_strategy_bundle(tree: &ExtractedTree) -> bool {
    let Ok(manifest_path) = locate_manifest(tree) else {
        return false;
    };
    let Ok(bytes) = std::fs::read(&tree.files[&manifest_path].path) else {
        return false;
    };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return false;
    };
    value
        .get("schema")
        .and_then(Value::as_str)
        .is_some_and(|schema| matches!(schema, V1_SCHEMA | V2_SCHEMA))
}

fn locate_manifest(tree: &ExtractedTree) -> Result<String, IngestionFormatError> {
    let manifests: Vec<_> = tree
        .files
        .keys()
        .filter(|path| path.as_str() == "manifest.json" || path.ends_with("/manifest.json"))
        .cloned()
        .collect();
    if manifests.len() != 1 {
        return Err(strategy_error(
            "strategy_manifest_invalid",
            format!(
                "策略包必须恰好包含一个 manifest.json，实际 {}",
                manifests.len()
            ),
        ));
    }
    Ok(manifests[0].clone())
}

/// 将已校验策略包写成根目录布局的确定性 ZIP，供 CAS 发布。
///
/// 输入树可以有单层根目录；canonical 输出始终把 `manifest.json`、`points.csv`、
/// `case.json` 和 `models/*.csv` 放在 ZIP 根下，执行侧只需按声明路径解包。
pub fn write_canonical_aoe_bundle(
    tree: &ExtractedTree,
    bundle: &ValidatedAoeBundle,
    destination: &Path,
) -> Result<(), IngestionFormatError> {
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| IngestionFormatError::io("strategy_publish_failed", error))?;
    }
    let file = std::fs::File::create(destination)
        .map_err(|error| IngestionFormatError::io("strategy_publish_failed", error))?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .unix_permissions(0o644);
    let manifest_path = if bundle.root_prefix.is_empty() {
        "manifest.json".to_string()
    } else {
        format!("{}/manifest.json", bundle.root_prefix)
    };
    write_zip_entry(
        &mut zip,
        options,
        "manifest.json",
        &tree.files[&manifest_path].path,
    )?;
    write_zip_entry(
        &mut zip,
        options,
        &bundle.points.path,
        &tree_file_path(tree, bundle, &bundle.points.path),
    )?;
    write_zip_entry(
        &mut zip,
        options,
        &bundle.case.path,
        &tree_file_path(tree, bundle, &bundle.case.path),
    )?;
    for model in &bundle.models {
        write_zip_entry(
            &mut zip,
            options,
            &model.path,
            &tree_file_path(tree, bundle, &model.path),
        )?;
    }
    zip.finish()
        .map(|_| ())
        .map_err(|error| strategy_error("strategy_publish_failed", error.to_string()))
}

fn tree_file_path(
    tree: &ExtractedTree,
    bundle: &ValidatedAoeBundle,
    relative: &str,
) -> std::path::PathBuf {
    if bundle.root_prefix.is_empty() {
        tree.files[relative].path.clone()
    } else {
        tree.files[&format!("{}/{}", bundle.root_prefix, relative)]
            .path
            .clone()
    }
}

fn write_zip_entry<W: Write + std::io::Seek>(
    zip: &mut ZipWriter<W>,
    options: SimpleFileOptions,
    name: &str,
    source: &Path,
) -> Result<(), IngestionFormatError> {
    zip.start_file(name, options)
        .map_err(|error| strategy_error("strategy_publish_failed", error.to_string()))?;
    let bytes = std::fs::read(source)
        .map_err(|error| IngestionFormatError::io("strategy_publish_failed", error))?;
    zip.write_all(&bytes)
        .map_err(|error| IngestionFormatError::io("strategy_publish_failed", error))
}

fn declared_v1(
    manifest: &Map<String, Value>,
) -> Result<Vec<(String, String, String)>, IngestionFormatError> {
    if manifest.contains_key("models")
        || manifest.contains_key("points")
        || manifest.contains_key("case")
    {
        return Err(strategy_error(
            "strategy_manifest_invalid",
            "v1 manifest 不能混用 models/points/case 对象",
        ));
    }
    let files = manifest
        .get("files")
        .and_then(Value::as_object)
        .ok_or_else(|| strategy_error("strategy_manifest_invalid", "v1 manifest 缺少 files"))?;
    let expected = ["model.csv", "points.csv", "case.json"];
    if files.len() != expected.len() || expected.iter().any(|name| !files.contains_key(*name)) {
        return Err(strategy_error(
            "strategy_manifest_invalid",
            "v1 manifest 必须精确声明 model.csv、points.csv、case.json",
        ));
    }
    let mut declared = Vec::with_capacity(files.len());
    for (path, sha) in files {
        let sha = sha.as_str().ok_or_else(|| {
            strategy_error("strategy_manifest_invalid", "v1 文件哈希必须是字符串")
        })?;
        let role = match path.as_str() {
            "model.csv" => "model",
            "points.csv" => "points",
            "case.json" => "case",
            _ => unreachable!("v1 path set is exact"),
        };
        declared.push((role.to_string(), path.clone(), sha.to_string()));
    }
    Ok(declared)
}

fn declared_v2(
    manifest: &Map<String, Value>,
) -> Result<Vec<(String, String, String)>, IngestionFormatError> {
    if manifest.contains_key("files") {
        return Err(strategy_error(
            "strategy_manifest_invalid",
            "v2 manifest 不能包含 files 映射",
        ));
    }
    let mut declared = Vec::new();
    let models = manifest
        .get("models")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            strategy_error("strategy_manifest_invalid", "v2 manifest 缺少 models 数组")
        })?;
    if models.is_empty() {
        return Err(strategy_error(
            "strategy_manifest_invalid",
            "models 不能为空",
        ));
    }
    if models.len() > AOE_STRATEGY_MAX_MODELS {
        return Err(strategy_error(
            "strategy_limit_exceeded",
            format!("模型文件数超过 {AOE_STRATEGY_MAX_MODELS}"),
        ));
    }
    for model in models {
        let model = model
            .as_object()
            .ok_or_else(|| strategy_error("strategy_manifest_invalid", "models 元素必须是对象"))?;
        let path = declared_file_path(model, "models")?;
        if !path.starts_with("models/") || !path.to_ascii_lowercase().ends_with(".csv") {
            return Err(strategy_error(
                "strategy_path_invalid",
                format!("模型文件必须是 models/*.csv: {path}"),
            ));
        }
        declared.push(("model".to_string(), path, declared_file_hash(model)?));
    }
    for (role, key) in [("points", "points"), ("case", "case")] {
        let object = manifest
            .get(key)
            .and_then(Value::as_object)
            .ok_or_else(|| {
                strategy_error(
                    "strategy_manifest_invalid",
                    format!("v2 manifest 缺少 {key} 对象"),
                )
            })?;
        let path = declared_file_path(object, key)?;
        if path == "manifest.json" {
            return Err(strategy_error(
                "strategy_path_invalid",
                "声明文件不能是 manifest.json",
            ));
        }
        declared.push((role.to_string(), path, declared_file_hash(object)?));
    }
    Ok(declared)
}

fn declared_file_path(
    object: &Map<String, Value>,
    role: &str,
) -> Result<String, IngestionFormatError> {
    let path = object
        .get("path")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| strategy_error("strategy_manifest_invalid", format!("{role} 缺少 path")))?;
    Ok(path.to_string())
}

fn declared_file_hash(object: &Map<String, Value>) -> Result<String, IngestionFormatError> {
    object
        .get("sha256")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| strategy_error("strategy_manifest_invalid", "声明文件缺少 sha256"))
}

fn required_string<'a>(
    manifest: &'a Map<String, Value>,
    key: &str,
) -> Result<&'a str, IngestionFormatError> {
    manifest
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| strategy_error("strategy_manifest_invalid", format!("manifest 缺少 {key}")))
}

fn validate_points(
    tree: &ExtractedTree,
    root_prefix: &str,
    points: &AoeBundleFile,
) -> Result<(), IngestionFormatError> {
    let path = if root_prefix.is_empty() {
        points.path.clone()
    } else {
        format!("{root_prefix}/{}", points.path)
    };
    let bytes = std::fs::read(&tree.files[&path].path)
        .map_err(|error| IngestionFormatError::io("strategy_points_read_failed", error))?;
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(false)
        .from_reader(bytes.as_slice());
    let headers = reader
        .headers()
        .map_err(|error| strategy_error("strategy_points_invalid", error.to_string()))?
        .clone();
    let column = |name: &str| {
        headers
            .iter()
            .position(|header| header.trim().eq_ignore_ascii_case(name))
    };
    for required in REQUIRED_POINTS_HEADER {
        if column(required).is_none() {
            return Err(strategy_error(
                "strategy_points_invalid",
                format!("points.csv 缺少表头 {required}"),
            ));
        }
    }
    let kind_index = column("kind").expect("required kind header");
    let element_index = column("element").expect("required element header");
    let alias_index = column("alias");
    let phase_index = column("phase");
    let terminal_index = column("terminal");
    let winding_index = column("winding");
    let command_index = column("command");
    let delay_index = column("delay_s");
    let mut aliases = BTreeSet::new();
    let mut rows = 0_usize;
    for (row, record) in reader.records().enumerate() {
        let record =
            record.map_err(|error| strategy_error("strategy_points_invalid", error.to_string()))?;
        let row = row + 2;
        let value = |index: Option<usize>| {
            index
                .and_then(|index| record.get(index))
                .map(str::trim)
                .unwrap_or_default()
        };
        let kind = value(Some(kind_index));
        if !POINT_KINDS.contains(&kind) {
            return Err(strategy_error(
                "strategy_points_invalid",
                format!("points.csv 第 {row} 行 kind 未知: {kind}"),
            ));
        }
        if value(Some(element_index)).is_empty() {
            return Err(strategy_error(
                "strategy_points_invalid",
                format!("points.csv 第 {row} 行 element 不能为空"),
            ));
        }
        let alias = value(alias_index);
        if !alias.is_empty() {
            if alias.len() > AOE_STRATEGY_MAX_ALIAS_BYTES {
                return Err(strategy_error(
                    "strategy_limit_exceeded",
                    format!(
                        "points.csv 第 {row} 行 alias 超过 {AOE_STRATEGY_MAX_ALIAS_BYTES} 字节"
                    ),
                ));
            }
            if RESERVED_ALIAS_SUFFIXES
                .iter()
                .any(|suffix| alias.ends_with(suffix))
                || is_numeric_address(alias)
            {
                return Err(strategy_error(
                    "strategy_points_invalid",
                    format!("points.csv 第 {row} 行 alias 是保留或数字地址: {alias}"),
                ));
            }
            let mut chars = alias.chars();
            if !chars
                .next()
                .is_some_and(|value| value.is_ascii_alphabetic() || value == '_')
                || !chars.all(|value| value.is_ascii_alphanumeric() || value == '_')
            {
                return Err(strategy_error(
                    "strategy_points_invalid",
                    format!("points.csv 第 {row} 行 alias 非法: {alias}"),
                ));
            }
            if !aliases.insert(alias.to_ascii_lowercase()) {
                return Err(strategy_error(
                    "strategy_points_invalid",
                    format!("points.csv alias 重复: {alias}"),
                ));
            }
        }
        let phase = value(phase_index);
        if !phase.is_empty() && !POINT_PHASES.contains(&phase.to_ascii_lowercase().as_str()) {
            return Err(strategy_error(
                "strategy_points_invalid",
                format!("points.csv 第 {row} 行 phase 非法: {phase}"),
            ));
        }
        for (name, index) in [("terminal", terminal_index), ("winding", winding_index)] {
            let raw = value(index);
            if !raw.is_empty() && !raw.parse::<u8>().ok().is_some_and(|value| value >= 1) {
                return Err(strategy_error(
                    "strategy_points_invalid",
                    format!("points.csv 第 {row} 行 {name} 必须是正整数"),
                ));
            }
        }
        let command = match value(command_index).to_ascii_lowercase().as_str() {
            "" | "false" | "0" | "no" => false,
            "true" | "1" | "yes" => true,
            _ => {
                return Err(strategy_error(
                    "strategy_points_invalid",
                    format!("points.csv 第 {row} 行 command 必须是布尔值"),
                ));
            }
        };
        if command && !WRITABLE_POINT_KINDS.contains(&kind) {
            return Err(strategy_error(
                "strategy_points_invalid",
                format!("points.csv 第 {row} 行只读 kind 不能标记 command: {kind}"),
            ));
        }
        let delay = value(delay_index);
        let delay_s = if delay.is_empty() {
            0.0
        } else {
            delay
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite() && *value >= 0.0)
                .ok_or_else(|| {
                    strategy_error(
                        "strategy_points_invalid",
                        format!("points.csv 第 {row} 行 delay_s 必须是有限非负数"),
                    )
                })?
        };
        if !command && delay_s != 0.0 {
            return Err(strategy_error(
                "strategy_points_invalid",
                format!("points.csv 第 {row} 行非 command 点不能设置 delay_s"),
            ));
        }
        rows += 1;
    }
    if rows == 0 {
        return Err(strategy_error(
            "strategy_points_invalid",
            "points.csv 至少需要一行点绑定",
        ));
    }
    Ok(())
}

fn is_numeric_address(name: &str) -> bool {
    let digits = name
        .strip_prefix('_')
        .or_else(|| name.strip_prefix('$'))
        .unwrap_or(name);
    !digits.is_empty() && digits.chars().all(|value| value.is_ascii_digit())
}

fn validate_models(
    tree: &ExtractedTree,
    root_prefix: &str,
    models: &[AoeBundleFile],
) -> Result<(), IngestionFormatError> {
    let mut all_aoe_ids = BTreeSet::new();
    for model in models {
        let path = if root_prefix.is_empty() {
            model.path.clone()
        } else {
            format!("{root_prefix}/{}", model.path)
        };
        let bytes = std::fs::read(&tree.files[&path].path)
            .map_err(|error| IngestionFormatError::io("strategy_model_read_failed", error))?;
        let mut reader = csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .from_reader(bytes.as_slice());
        let mut block = None;
        let mut model_rows = 0_usize;
        let mut event_ids: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        let mut actions = Vec::<(u64, u64, u64)>::new();
        for (line, record) in reader.records().enumerate() {
            let record = record.map_err(|error| {
                strategy_error(
                    "strategy_model_invalid",
                    format!("{} 第 {} 行: {error}", model.path, line + 1),
                )
            })?;
            if record.iter().all(|value| value.trim().is_empty()) {
                continue;
            }
            if record.len() != 7 {
                return Err(strategy_error(
                    "strategy_model_invalid",
                    format!("{} 第 {} 行必须是 7 列", model.path, line + 1),
                ));
            }
            let first = record.get(0).unwrap_or_default().trim();
            if first.eq_ignore_ascii_case("AOE ID") {
                block = Some(block_kind(record.get(1).unwrap_or_default().trim())?);
                continue;
            }
            let Some(kind) = block else {
                return Err(strategy_error(
                    "strategy_model_invalid",
                    format!("{} 第 {} 行出现在块头之前", model.path, line + 1),
                ));
            };
            let aoe_id = first.parse::<u64>().map_err(|_| {
                strategy_error(
                    "strategy_model_invalid",
                    format!("{} 第 {} 行 AOE ID 不是整数", model.path, line + 1),
                )
            })?;
            match kind {
                Model => {
                    let enabled = match record
                        .get(1)
                        .unwrap_or_default()
                        .trim()
                        .to_ascii_lowercase()
                        .as_str()
                    {
                        "true" | "1" => true,
                        "false" | "0" => false,
                        _ => {
                            return Err(strategy_error(
                                "strategy_model_invalid",
                                format!("{} 第 {} 行 Enabled 必须是布尔值", model.path, line + 1),
                            ));
                        }
                    };
                    model_rows += 1;
                    if !enabled {
                        continue;
                    }
                    if record.get(2).unwrap_or_default().trim().is_empty() {
                        return Err(strategy_error(
                            "strategy_model_invalid",
                            format!("{} 第 {} 行 AOE name 不能为空", model.path, line + 1),
                        ));
                    }
                    let trigger = record.get(3).unwrap_or_default().trim();
                    let normalized = trigger.to_ascii_lowercase().replace(['_', '-'], "");
                    match normalized.as_str() {
                        "eventdrive" => {}
                        "simplerepeat" => {
                            let period = record
                                .get(4)
                                .unwrap_or_default()
                                .trim()
                                .parse::<u64>()
                                .map_err(|_| {
                                    strategy_error(
                                        "strategy_model_invalid",
                                        format!(
                                            "{} 第 {} 行 Simple_Repeat 周期必须是正整数毫秒",
                                            model.path,
                                            line + 1
                                        ),
                                    )
                                })?;
                            if period == 0 {
                                return Err(strategy_error(
                                    "strategy_model_invalid",
                                    format!(
                                        "{} 第 {} 行 Simple_Repeat 周期必须至少 1ms",
                                        model.path,
                                        line + 1
                                    ),
                                ));
                            }
                        }
                        _ => {
                            return Err(strategy_error(
                                "strategy_model_invalid",
                                format!(
                                    "{} 第 {} 行 Trigger Type 不受支持: {trigger}",
                                    model.path,
                                    line + 1
                                ),
                            ));
                        }
                    }
                    if !all_aoe_ids.insert(aoe_id) {
                        return Err(strategy_error(
                            "strategy_model_invalid",
                            format!("AOE ID 重复: {aoe_id}"),
                        ));
                    }
                }
                Event => {
                    let event_id = record
                        .get(1)
                        .unwrap_or_default()
                        .trim()
                        .parse::<u64>()
                        .map_err(|_| {
                            strategy_error(
                                "strategy_model_invalid",
                                format!("{} 第 {} 行 event ID 不是整数", model.path, line + 1),
                            )
                        })?;
                    if record.get(2).unwrap_or_default().trim().is_empty() {
                        return Err(strategy_error(
                            "strategy_model_invalid",
                            format!("{} 第 {} 行事件缺少 Name", model.path, line + 1),
                        ));
                    }
                    let node_type = record.get(3).unwrap_or_default().trim().to_uppercase();
                    match node_type.as_str() {
                        "SWITCH2" => {}
                        "CONDITION" | "SWITCH" => {
                            if record.get(5).unwrap_or_default().trim().is_empty() {
                                return Err(strategy_error(
                                    "strategy_model_invalid",
                                    format!("{} 第 {} 行事件缺少 Expression", model.path, line + 1),
                                ));
                            }
                            let timeout = record
                                .get(4)
                                .unwrap_or_default()
                                .trim()
                                .parse::<u64>()
                                .map_err(|_| {
                                strategy_error(
                                    "strategy_model_invalid",
                                    format!(
                                        "{} 第 {} 行 Timeout(ms) 必须是非负整数",
                                        model.path,
                                        line + 1
                                    ),
                                )
                            })?;
                            if timeout != 0 {
                                return Err(strategy_error(
                                    "strategy_model_invalid",
                                    format!(
                                        "{} 第 {} 行 Timeout(ms) 必须为 0；PSA 同步策略不支持事件超时",
                                        model.path,
                                        line + 1
                                    ),
                                ));
                            }
                        }
                        _ => {
                            return Err(strategy_error(
                                "strategy_model_invalid",
                                format!(
                                    "{} 第 {} 行事件 Type 不受支持: {node_type}",
                                    model.path,
                                    line + 1
                                ),
                            ));
                        }
                    }
                    if !event_ids.entry(aoe_id).or_default().insert(event_id) {
                        return Err(strategy_error(
                            "strategy_model_invalid",
                            format!("事件 ID 重复: AOE {aoe_id} event {event_id}"),
                        ));
                    }
                }
                Action => {
                    let raw = record.get(1).unwrap_or_default().trim();
                    let (source, target) = raw.split_once(';').ok_or_else(|| {
                        strategy_error(
                            "strategy_model_invalid",
                            format!(
                                "{} 第 {} 行动作节点必须是 source;target",
                                model.path,
                                line + 1
                            ),
                        )
                    })?;
                    let source = source.trim().parse::<u64>().map_err(|_| {
                        strategy_error("strategy_model_invalid", "动作 source event 不是整数")
                    })?;
                    let target = target.trim().parse::<u64>().map_err(|_| {
                        strategy_error("strategy_model_invalid", "动作 target event 不是整数")
                    })?;
                    if source == target {
                        return Err(strategy_error(
                            "strategy_model_invalid",
                            format!(
                                "{} 第 {} 行动作 source 与 target 不能相同",
                                model.path,
                                line + 1
                            ),
                        ));
                    }
                    let action_type = record.get(4).unwrap_or_default().trim();
                    if !matches!(
                        action_type.to_ascii_lowercase().as_str(),
                        "none" | "set_points" | "setpoints" | "set_points2" | "setpoints2"
                    ) {
                        return Err(strategy_error(
                            "strategy_model_invalid",
                            format!(
                                "{} 第 {} 行动作类型不受支持: {action_type}",
                                model.path,
                                line + 1
                            ),
                        ));
                    }
                    actions.push((aoe_id, source, target));
                }
                Variable => {}
            }
        }
        if model_rows == 0 {
            return Err(strategy_error(
                "strategy_model_invalid",
                format!("{} 没有模型行", model.path),
            ));
        }
        for (aoe_id, source, target) in actions {
            let events = event_ids.get(&aoe_id).cloned().unwrap_or_default();
            if !events.contains(&source) || !events.contains(&target) {
                return Err(strategy_error(
                    "strategy_model_invalid",
                    format!("AOE {aoe_id} 的动作引用了未定义事件 {source};{target}"),
                ));
            }
        }
        if all_aoe_ids.len() > AOE_STRATEGY_MAX_MODELS {
            return Err(strategy_error(
                "strategy_limit_exceeded",
                format!("模型数超过 {AOE_STRATEGY_MAX_MODELS}"),
            ));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy)]
enum BlockKind {
    Model,
    Variable,
    Event,
    Action,
}
use BlockKind::{Action, Event, Model, Variable};

fn block_kind(label: &str) -> Result<BlockKind, IngestionFormatError> {
    match label.to_ascii_lowercase().as_str() {
        "enabled" => Ok(Model),
        "variable definition" => Ok(Variable),
        "event id" => Ok(Event),
        "source and target node" => Ok(Action),
        _ => Err(strategy_error(
            "strategy_model_invalid",
            format!("未知模型块头: {label}"),
        )),
    }
}

fn content_hash(
    schema: &str,
    models: &[AoeBundleFile],
    points: &AoeBundleFile,
    case: &AoeBundleFile,
) -> Result<String, IngestionFormatError> {
    let value = serde_json::json!({
        "schema": schema,
        "policyVersion": AOE_STRATEGY_POLICY_VERSION,
        "models": models.iter().map(|file| serde_json::json!({
            "path": file.path,
            "sha256": file.sha256,
        })).collect::<Vec<_>>(),
        "points": {"path": points.path, "sha256": points.sha256},
        "case": {"path": case.path, "sha256": case.sha256},
    });
    let bytes = serde_json::to_vec(&value)
        .map_err(|error| strategy_error("strategy_manifest_invalid", error.to_string()))?;
    Ok(hex::encode(Sha256::digest(bytes)))
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn strategy_error(code: &'static str, message: impl Into<String>) -> IngestionFormatError {
    IngestionFormatError::new(code, message)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use sha2::{Digest, Sha256};

    use super::{AOE_STRATEGY_POLICY_VERSION, validate_aoe_bundle};
    use crate::ingestion::{ExtractedTree, TreeFile};

    fn sha(bytes: &[u8]) -> String {
        hex::encode(Sha256::digest(bytes))
    }

    fn tree(files: &[(&str, &[u8])]) -> (tempfile::TempDir, ExtractedTree) {
        let root = tempfile::tempdir().unwrap();
        let mut paths = BTreeMap::new();
        for (relative, bytes) in files {
            let path = root.path().join(relative);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(&path, bytes).unwrap();
            paths.insert(
                (*relative).to_string(),
                TreeFile {
                    relative_path: (*relative).to_string(),
                    path,
                    size_bytes: bytes.len() as u64,
                    sha256: sha(bytes),
                },
            );
        }
        let tree = ExtractedTree {
            root: root.path().to_path_buf(),
            files: paths,
        };
        (root, tree)
    }

    fn v2_manifest(models: &[(&str, &[u8])], points: &[u8], case: &[u8]) -> Vec<u8> {
        let models = models
            .iter()
            .map(|(path, bytes)| serde_json::json!({"path": path, "sha256": sha(bytes)}))
            .collect::<Vec<_>>();
        serde_json::to_vec(&serde_json::json!({
            "schema": "psa.aoe.strategy.bundle.v2",
            "policy_version": AOE_STRATEGY_POLICY_VERSION,
            "points": {"path": "points.csv", "sha256": sha(points)},
            "case": {"path": "case.json", "sha256": sha(case)},
            "models": models,
        }))
        .unwrap()
    }

    const MODEL: &[u8] = b"AOE ID,Enabled,AOE name,Trigger Type,Trigger Parameter,Variable Definition,\n70001,TRUE,cap,Event_Drive,,,\n,,,,,,\nAOE ID,event ID,Name,Type,Timeout(ms),Expression,\n70001,1,low,Condition,0,load_v < 228,\n70001,2,done,Condition,0,1,\n,,,,,,\nAOE ID,Source and Target Node,Name,Fail Mode,Type,Action Parameters1,Action Parameters2\n70001,1;2,close,DEFAULT,SET_POINTS,cap:1,\n";
    const POINTS: &[u8] = b"alias,kind,element,phase,command,delay_s\ncap,capacitor_states,Capacitor.cap,,true,60\nload_v,bus_vmag,load,avg,false,\n";
    const CASE: &[u8] = br#"{"case_id":"test"}"#;

    #[test]
    fn accepts_v2_bundle_and_hashes_canonical_identity() {
        let manifest = v2_manifest(&[("models/01.csv", MODEL)], POINTS, CASE);
        let (_root, tree) = tree(&[
            ("strategy/manifest.json", &manifest),
            ("strategy/models/01.csv", MODEL),
            ("strategy/points.csv", POINTS),
            ("strategy/case.json", CASE),
        ]);
        let bundle = validate_aoe_bundle(&tree).unwrap();
        assert_eq!(bundle.root_prefix, "strategy");
        assert_eq!(bundle.models.len(), 1);
        assert_eq!(bundle.policy_version, 1);
        assert_eq!(bundle.content_hash.len(), 64);
        assert_eq!(bundle.files.len(), 3);
    }

    #[test]
    fn accepts_v1_bundle() {
        let manifest = serde_json::to_vec(&serde_json::json!({
            "schema": "psa.aoe.strategy.bundle.v1",
            "policy_version": AOE_STRATEGY_POLICY_VERSION,
            "files": {
                "model.csv": sha(MODEL),
                "points.csv": sha(POINTS),
                "case.json": sha(CASE),
            },
        }))
        .unwrap();
        let (_root, tree) = tree(&[
            ("manifest.json", &manifest),
            ("model.csv", MODEL),
            ("points.csv", POINTS),
            ("case.json", CASE),
        ]);
        let bundle = validate_aoe_bundle(&tree).unwrap();
        assert_eq!(bundle.root_prefix, "");
        assert_eq!(bundle.models[0].path, "model.csv");
    }

    #[test]
    fn rejects_hash_mismatch_and_undeclared_files() {
        let manifest = v2_manifest(&[("models/01.csv", MODEL)], POINTS, CASE);
        let (_root, bad_hash) = tree(&[
            ("manifest.json", &manifest),
            ("models/01.csv", b"changed"),
            ("points.csv", POINTS),
            ("case.json", CASE),
        ]);
        assert_eq!(
            validate_aoe_bundle(&bad_hash).unwrap_err().code(),
            "strategy_hash_mismatch"
        );
        let (_root, extra) = tree(&[
            ("manifest.json", &manifest),
            ("models/01.csv", MODEL),
            ("points.csv", POINTS),
            ("case.json", CASE),
            ("models/02.csv", MODEL),
        ]);
        assert_eq!(
            validate_aoe_bundle(&extra).unwrap_err().code(),
            "strategy_bundle_invalid"
        );
    }

    #[test]
    fn rejects_bad_points_and_model_blocks() {
        let duplicate_points =
            b"alias,kind,element,phase,command,delay_s\nx,bus_vmag,e,,false,\nx,bus_vmag,e,,false,\n";
        let manifest = v2_manifest(&[("models/01.csv", MODEL)], duplicate_points, CASE);
        let (_root, duplicate_alias) = tree(&[
            ("manifest.json", &manifest),
            ("models/01.csv", MODEL),
            ("points.csv", duplicate_points),
            ("case.json", CASE),
        ]);
        assert_eq!(
            validate_aoe_bundle(&duplicate_alias).unwrap_err().code(),
            "strategy_points_invalid"
        );
        let bad_model = b"AOE ID,Enabled,AOE name,Trigger Type,Trigger Parameter,Variable Definition,\n70001,TRUE,cap,Event_Drive,,,\n70001,TRUE,cap,Event_Drive,,,\n";
        let manifest = v2_manifest(&[("models/01.csv", bad_model)], POINTS, CASE);
        let (_root, duplicate_model) = tree(&[
            ("manifest.json", &manifest),
            ("models/01.csv", bad_model),
            ("points.csv", POINTS),
            ("case.json", CASE),
        ]);
        assert_eq!(
            validate_aoe_bundle(&duplicate_model).unwrap_err().code(),
            "strategy_model_invalid"
        );
    }

    #[test]
    fn rejects_path_escape() {
        let manifest = serde_json::to_vec(&serde_json::json!({
            "schema": "psa.aoe.strategy.bundle.v2",
            "policy_version": 1,
            "points": {"path": "../points.csv", "sha256": sha(POINTS)},
            "case": {"path": "case.json", "sha256": sha(CASE)},
            "models": [{"path": "models/01.csv", "sha256": sha(MODEL)}],
        }))
        .unwrap();
        let (_root, tree) = tree(&[
            ("manifest.json", &manifest),
            ("models/01.csv", MODEL),
            ("points.csv", POINTS),
            ("case.json", CASE),
        ]);
        assert_eq!(
            validate_aoe_bundle(&tree).unwrap_err().code(),
            "archive_path_escape"
        );
    }

    #[test]
    fn model_paths_must_live_under_models() {
        let manifest = v2_manifest(&[("01.csv", MODEL)], POINTS, CASE);
        let (_root, tree) = tree(&[
            ("manifest.json", &manifest),
            ("01.csv", MODEL),
            ("points.csv", POINTS),
            ("case.json", CASE),
        ]);
        assert_eq!(
            validate_aoe_bundle(&tree).unwrap_err().code(),
            "strategy_path_invalid"
        );
    }

    fn validate_points(points: &[u8], model: &[u8]) -> Result<(), &'static str> {
        let manifest = v2_manifest(&[("models/01.csv", model)], points, CASE);
        let (_root, tree) = tree(&[
            ("manifest.json", &manifest),
            ("models/01.csv", model),
            ("points.csv", points),
            ("case.json", CASE),
        ]);
        validate_aoe_bundle(&tree)
            .map(|_| ())
            .map_err(|error| error.code())
    }

    #[test]
    fn accepts_documented_optional_point_columns_and_command_encodings() {
        let minimal = b"kind,element\nbus_vmag,Bus.b1\ncapacitor_states,Capacitor.cap\n";
        validate_points(minimal, MODEL).unwrap();

        let reordered = b"command,delay_s,kind,alias,element,terminal,winding\n1,60,capacitor_states,cap,Capacitor.cap,,\nno,,bus_vmag,load_v,load,,\nyes,0,switch_state,sw,Switch.s1,1,\n";
        validate_points(reordered, MODEL).unwrap();
    }

    #[test]
    fn rejects_invalid_point_bindings() {
        for points in [
            b"kind,element,command\nbus_vmag,Bus.b1,true\n".as_slice(),
            b"kind,element,command,delay_s\ncapacitor_states,Capacitor.cap,true,-1\n".as_slice(),
            b"kind,element,command,delay_s\nload_p,Load.l,false,5\n".as_slice(),
            b"kind,element,alias\nbus_vmag,Bus.b1,Load_V\nbus_vmag,Bus.b2,load_v\n".as_slice(),
            b"kind,element,alias\nbus_vmag,Bus.b1,load_v_dt\n".as_slice(),
            b"kind,element\nunknown_kind,Bus.b1\n".as_slice(),
        ] {
            assert_eq!(
                validate_points(points, MODEL).unwrap_err(),
                "strategy_points_invalid"
            );
        }
    }

    #[test]
    fn rejects_non_zero_event_timeout() {
        let model = std::str::from_utf8(MODEL)
            .unwrap()
            .replace("70001,1,low,Condition,0,", "70001,1,low,Condition,5,");
        assert_eq!(
            validate_points(POINTS, model.as_bytes()).unwrap_err(),
            "strategy_model_invalid"
        );
    }

    #[test]
    fn accepts_documented_trigger_enabled_and_switch2_forms() {
        let model = b"AOE ID,Enabled,AOE name,Trigger Type,Trigger Parameter,Variable Definition,\n70001,1,cap,EVENTDRIVE,,,\n,,,,,,\nAOE ID,event ID,Name,Type,Timeout(ms),Expression,\n70001,1,root,Condition,0,1,\n70001,2,choice,SWITCH2,,,\n,,,,,,\nAOE ID,Source and Target Node,Name,Fail Mode,Type,Action Parameters1,Action Parameters2\n70001,1;2,act,DEFAULT,NONE,,\n";
        validate_points(POINTS, model).unwrap();
    }

    #[test]
    fn accepts_disabled_model_rows_without_trigger_validation() {
        let model =
            b"AOE ID,Enabled,AOE name,Trigger Type,Trigger Parameter,Variable Definition,\n70001,FALSE,disabled,Not_A_Trigger,,,\n";
        validate_points(POINTS, model).unwrap();
    }

    #[test]
    fn rejects_invalid_trigger_period_and_self_action() {
        let zero_period = b"AOE ID,Enabled,AOE name,Trigger Type,Trigger Parameter,Variable Definition,\n70001,TRUE,cap,Simple_Repeat,0,,\n";
        assert_eq!(
            validate_points(POINTS, zero_period).unwrap_err(),
            "strategy_model_invalid"
        );
        let self_action = std::str::from_utf8(MODEL)
            .unwrap()
            .replace("70001,1;2,close", "70001,1;1,close");
        assert_eq!(
            validate_points(POINTS, self_action.as_bytes()).unwrap_err(),
            "strategy_model_invalid"
        );
    }
}
