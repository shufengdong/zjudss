//! Z4：`sparrowzz/dss/helics` 文档/catalog/案例快照与按需知识。
//!
//! 该快照与 tensoreval 的 `EngineResourceSnapshot` 完全独立：只在配置
//! `PSA_HELICS_BIN` 时加载，校验 `docs/catalog`、已发布案例和发行二进制能力，
//! 并按本次实际读取字节发布不可变身份。文档不是案例；案例发现必须与 catalog
//! 精确一致。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::EngineResourceError;
use crate::adapters::helics::HelicsCapabilities;

const HELICS_ENGINE_KIND: &str = "psa_helics";
const HELICS_ENGINE_CONTRACT: &str = "psa-helics-parquet-v1";
const DOCS_SCHEMA_ID: &str = "psa-helics.docs";
const DOCS_SCHEMA_VERSION: u32 = 1;
const CATALOG_SCHEMA_ID: &str = "psa-helics.catalog";
const CATALOG_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
/// 一个已发布 HELICS 案例的只读身份。
pub struct HelicsCase {
    pub case_id: String,
    pub study: String,
    pub manifest_sha256: String,
    pub required_capabilities: Vec<String>,
    pub platforms: Vec<String>,
    pub status: String,
    /// 案例选中的 QSTS 变体。
    pub variant: Option<String>,
    /// 分区网络 id；首个非微电网网络为配电网。
    pub networks: Vec<String>,
    /// 微电网 id。
    pub microgrids: Vec<String>,
    /// 物理 tick 数。
    pub tick_count: Option<u32>,
    /// tick 秒数。
    pub step_s: Option<f64>,
    /// 模板默认 PCC 连接。
    pub pcc_defaults: Vec<HelicsPccDefault>,
    #[serde(skip_serializing)]
    pub root: PathBuf,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
/// 模板案例中的默认 PCC 连接。
pub struct HelicsPccDefault {
    pub microgrid: String,
    pub distribution_bus: String,
    pub microgrid_bus: String,
    pub zb_r: f64,
    pub zb_x: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// 文档章节；`id` 来自 `document_index.json`，跨版本稳定。
pub struct HelicsDocSection {
    pub id: String,
    pub title: String,
    pub file: String,
    pub anchor: String,
    pub summary: String,
    pub content: String,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
/// 文档检索命中。
pub struct HelicsDocHit {
    pub section_id: String,
    pub title: String,
    pub file: String,
    pub snippet: String,
}

#[derive(Debug, Clone)]
/// 本次启动验证后的 HELICS 文档、案例和知识索引。
pub struct HelicsResourceSnapshot {
    pub id: String,
    pub root: PathBuf,
    pub docs_root: PathBuf,
    pub catalog_sha256: String,
    pub docs_manifest_sha256: String,
    pub engine_kind: String,
    pub engine_contract: String,
    pub cases: Vec<HelicsCase>,
    pub sections: Vec<HelicsDocSection>,
}

impl HelicsResourceSnapshot {
    /// 从 `SPARROWZZ_DIR/dss/helics` 加载并验证文档、catalog 与全部案例。
    pub fn load(
        sparrowzz_dir: &Path,
        capabilities: &HelicsCapabilities,
    ) -> Result<Self, EngineResourceError> {
        let root = sparrowzz_dir.join("dss/helics");
        let root = root.canonicalize().map_err(|error| {
            EngineResourceError::new(
                "helics_resource_root_invalid",
                format!("{} 不可用：{error}", root.display()),
            )
        })?;
        if !root.is_dir() {
            return Err(EngineResourceError::new(
                "helics_resource_root_invalid",
                "dss/helics 不是目录",
            ));
        }
        let docs_root = root.join("docs");
        let (docs_manifest, docs_manifest_sha256) = load_docs_manifest(&docs_root)?;
        check_engine_contract(&docs_root, capabilities, &docs_manifest)?;
        let sections = load_docs_sections(&docs_root, &docs_manifest)?;
        let catalog_path = root.join("catalog.json");
        let catalog_bytes = fs::read(&catalog_path).map_err(|error| {
            EngineResourceError::new(
                "helics_catalog_missing",
                format!("读取 {} 失败：{error}", catalog_path.display()),
            )
        })?;
        let catalog_sha256 = sha256(&catalog_bytes);
        let catalog: Catalog = serde_json::from_slice(&catalog_bytes).map_err(|error| {
            EngineResourceError::new(
                "helics_catalog_invalid",
                format!("解析 {} 失败：{error}", catalog_path.display()),
            )
        })?;
        if catalog.schema_id != CATALOG_SCHEMA_ID
            || catalog.schema_version != CATALOG_SCHEMA_VERSION
        {
            return Err(EngineResourceError::new(
                "helics_catalog_schema_unsupported",
                format!(
                    "catalog schema 必须为 {CATALOG_SCHEMA_ID}/{CATALOG_SCHEMA_VERSION}，实际 {}/{}",
                    catalog.schema_id, catalog.schema_version
                ),
            ));
        }
        if catalog.engine_kind != HELICS_ENGINE_KIND
            || catalog.engine_contract != HELICS_ENGINE_CONTRACT
        {
            return Err(EngineResourceError::new(
                "helics_catalog_schema_unsupported",
                "catalog engine kind/contract 不匹配",
            ));
        }
        let cases = load_cases(&root, &catalog, capabilities)?;
        let mut hasher = Sha256::new();
        hasher.update(&catalog_bytes);
        hasher.update(docs_manifest_sha256.as_bytes());
        for case in &cases {
            hasher.update(case.case_id.as_bytes());
            hasher.update(b"\0");
            hasher.update(case.manifest_sha256.as_bytes());
            hasher.update(b"\0");
        }
        let id = hex::encode(hasher.finalize());
        Ok(Self {
            id,
            root,
            docs_root,
            catalog_sha256,
            docs_manifest_sha256,
            engine_kind: catalog.engine_kind,
            engine_contract: catalog.engine_contract,
            cases,
            sections,
        })
    }

    /// 原子写入本次快照的机器身份；源树保持只读。
    pub fn publish(&self, data_dir: &Path) -> Result<PathBuf, EngineResourceError> {
        let directory = data_dir.join("helics-resources");
        fs::create_dir_all(&directory).map_err(EngineResourceError::io)?;
        let target = directory.join(format!("{}.json", self.id));
        let payload = serde_json::json!({
            "schema_id": "psa-helics.zjudss-snapshot",
            "schema_version": 1,
            "id": self.id,
            "root": self.root,
            "catalog_sha256": self.catalog_sha256,
            "docs_manifest_sha256": self.docs_manifest_sha256,
            "engine_kind": self.engine_kind,
            "engine_contract": self.engine_contract,
            "cases": self.cases,
            "sections": self.sections.iter().map(|section| serde_json::json!({
                "id": section.id,
                "title": section.title,
                "file": section.file,
                "hash": section.hash,
            })).collect::<Vec<_>>(),
        });
        let text = serde_json::to_vec_pretty(&payload).map_err(|error| {
            EngineResourceError::new("helics_snapshot_invalid", error.to_string())
        })?;
        let staging = directory.join(format!(".{}.tmp-{}", self.id, std::process::id()));
        fs::write(&staging, text).map_err(EngineResourceError::io)?;
        fs::rename(&staging, &target).map_err(EngineResourceError::io)?;
        Ok(target)
    }

    /// 按标题/摘要/正文检索章节；只返回本快照的 HELICS 文档。
    pub fn search(&self, query: &str, max_chars: usize) -> Vec<HelicsDocHit> {
        let terms: Vec<String> = query
            .split_whitespace()
            .map(|term| term.to_lowercase())
            .collect();
        if terms.is_empty() || max_chars == 0 {
            return Vec::new();
        }
        let mut ranked: Vec<(usize, &HelicsDocSection)> = self
            .sections
            .iter()
            .filter_map(|section| {
                let haystack = format!(
                    "{}\n{}\n{}",
                    section.title, section.summary, section.content
                )
                .to_lowercase();
                let score = terms
                    .iter()
                    .filter(|term| haystack.contains(term.as_str()))
                    .count();
                (score > 0).then_some((score, section))
            })
            .collect();
        ranked.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then_with(|| left.1.id.cmp(&right.1.id))
        });
        let mut remaining = max_chars;
        let mut hits = Vec::new();
        for (_, section) in ranked {
            if remaining == 0 {
                break;
            }
            let snippet: String = section.content.chars().take(remaining.min(320)).collect();
            remaining = remaining.saturating_sub(snippet.chars().count());
            hits.push(HelicsDocHit {
                section_id: section.id.clone(),
                title: section.title.clone(),
                file: section.file.clone(),
                snippet,
            });
        }
        hits
    }

    /// 按稳定 section ID 读取有界内容。
    pub fn read(
        &self,
        section_id: &str,
        max_chars: usize,
    ) -> Result<(HelicsDocSection, String), EngineResourceError> {
        let section = self
            .sections
            .iter()
            .find(|section| section.id == section_id)
            .ok_or_else(|| {
                EngineResourceError::new(
                    "helics_doc_section_missing",
                    format!("未知文档章节：{section_id}"),
                )
            })?;
        let content = section.content.chars().take(max_chars).collect();
        Ok((section.clone(), content))
    }
}

#[derive(Debug, Deserialize)]
struct DocsManifest {
    schema_id: String,
    schema_version: u32,
    engine_contract: String,
    contract_version: u32,
    files: Vec<DocsFile>,
    sections: Vec<DocsSectionRef>,
}

#[derive(Debug, Deserialize)]
struct DocsFile {
    path: String,
    byte_size: u64,
    sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct DocsSectionRef {
    id: String,
    title: String,
    file: String,
    anchor: String,
    summary: String,
}

#[derive(Debug, Deserialize)]
struct DocumentIndex {
    schema_id: String,
    schema_version: u32,
    sections: Vec<DocsSectionRef>,
}

#[derive(Debug, Deserialize)]
struct EngineJson {
    engine_kind: String,
    engine_contract: String,
    contract_version: u32,
    case_schema: CaseSchemaJson,
    capabilities: Vec<String>,
    #[serde(default)]
    roles: Vec<String>,
    #[serde(default)]
    output_formats: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct CaseSchemaJson {
    id: String,
    version: u32,
}

#[derive(Debug, Deserialize)]
struct Catalog {
    schema_id: String,
    schema_version: u32,
    engine_kind: String,
    engine_contract: String,
    #[serde(default)]
    cases: Vec<CatalogCase>,
}

#[derive(Debug, Deserialize)]
struct CatalogCase {
    case_id: String,
    study: String,
    manifest_sha256: String,
    #[serde(default)]
    required_capabilities: Vec<String>,
    #[serde(default)]
    platforms: Vec<String>,
    status: String,
}

#[derive(Debug, Deserialize)]
struct CaseManifest {
    schema_id: String,
    schema_version: u32,
    case_id: String,
    study: String,
    engine_contract: String,
    #[serde(default)]
    required_capabilities: Vec<String>,
    #[serde(default)]
    platforms: Vec<String>,
    files: Vec<CaseFile>,
}

#[derive(Debug, Deserialize)]
struct CaseFile {
    path: String,
    byte_size: u64,
    sha256: String,
}

fn load_docs_manifest(docs_root: &Path) -> Result<(DocsManifest, String), EngineResourceError> {
    let path = docs_root.join("catalog/manifest.json");
    let bytes = fs::read(&path).map_err(|error| {
        EngineResourceError::new(
            "helics_docs_missing",
            format!("读取 {} 失败：{error}", path.display()),
        )
    })?;
    let manifest: DocsManifest = serde_json::from_slice(&bytes).map_err(|error| {
        EngineResourceError::new(
            "helics_docs_invalid",
            format!("解析 {} 失败：{error}", path.display()),
        )
    })?;
    if manifest.schema_id != DOCS_SCHEMA_ID || manifest.schema_version != DOCS_SCHEMA_VERSION {
        return Err(EngineResourceError::new(
            "helics_docs_schema_unsupported",
            format!(
                "docs schema 必须为 {DOCS_SCHEMA_ID}/{DOCS_SCHEMA_VERSION}，实际 {}/{}",
                manifest.schema_id, manifest.schema_version
            ),
        ));
    }
    if manifest.engine_contract != HELICS_ENGINE_CONTRACT || manifest.contract_version == 0 {
        return Err(EngineResourceError::new(
            "helics_docs_schema_unsupported",
            "docs engine contract/version 不匹配",
        ));
    }
    let mut seen = BTreeSet::new();
    for file in &manifest.files {
        validate_relative(&file.path)?;
        if !seen.insert(file.path.clone()) {
            return Err(EngineResourceError::new(
                "helics_docs_invalid",
                format!("文档重复：{}", file.path),
            ));
        }
        let path = safe_join(docs_root, &file.path)?;
        let metadata = fs::symlink_metadata(&path).map_err(|error| {
            EngineResourceError::new(
                "helics_docs_missing",
                format!("{} 不可用：{error}", path.display()),
            )
        })?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(EngineResourceError::new(
                "helics_docs_invalid",
                format!("{} 必须是普通文件", file.path),
            ));
        }
        let bytes = fs::read(&path).map_err(EngineResourceError::io)?;
        if bytes.len() as u64 != file.byte_size {
            return Err(EngineResourceError::new(
                "helics_docs_hash_mismatch",
                format!("{} 字节数不一致", file.path),
            ));
        }
        if sha256(&bytes) != file.sha256 {
            return Err(EngineResourceError::new(
                "helics_docs_hash_mismatch",
                format!("{} 哈希不一致", file.path),
            ));
        }
    }
    let index_path = docs_root.join("catalog/document_index.json");
    let index: DocumentIndex = read_json(&index_path)?;
    if index.schema_id != "psa-helics.docs.index" || index.schema_version != DOCS_SCHEMA_VERSION {
        return Err(EngineResourceError::new(
            "helics_docs_schema_unsupported",
            "document_index schema 不匹配",
        ));
    }
    if index.sections != manifest.sections {
        return Err(EngineResourceError::new(
            "helics_docs_invalid",
            "document_index 与 manifest sections 不一致",
        ));
    }
    let mut ids = BTreeSet::new();
    for section in &manifest.sections {
        if !ids.insert(section.id.as_str()) {
            return Err(EngineResourceError::new(
                "helics_docs_invalid",
                format!("section ID 重复：{}", section.id),
            ));
        }
        if !seen.contains(&section.file) {
            return Err(EngineResourceError::new(
                "helics_docs_invalid",
                format!("section {} 引用了未登记文件 {}", section.id, section.file),
            ));
        }
    }
    verify_docs_tree(docs_root, &seen)?;
    Ok((manifest, sha256(&bytes)))
}

fn verify_docs_tree(
    docs_root: &Path,
    listed: &BTreeSet<String>,
) -> Result<(), EngineResourceError> {
    let mut actual = BTreeSet::new();
    collect_relative(docs_root, docs_root, &mut actual)?;
    actual.remove("catalog/manifest.json");
    if actual != *listed {
        return Err(EngineResourceError::new(
            "helics_docs_invalid",
            format!(
                "docs 文件集合与 manifest 不一致：{:?}",
                actual.difference(listed).collect::<Vec<_>>()
            ),
        ));
    }
    Ok(())
}

fn load_docs_sections(
    docs_root: &Path,
    manifest: &DocsManifest,
) -> Result<Vec<HelicsDocSection>, EngineResourceError> {
    let mut sections = Vec::new();
    for section in &manifest.sections {
        let path = safe_join(docs_root, &section.file)?;
        let text = fs::read_to_string(&path).map_err(EngineResourceError::io)?;
        let content = extract_section(&text, &section.anchor).ok_or_else(|| {
            EngineResourceError::new(
                "helics_docs_invalid",
                format!(
                    "{} 缺少 section {} 的锚点 {}",
                    section.file, section.id, section.anchor
                ),
            )
        })?;
        sections.push(HelicsDocSection {
            id: section.id.clone(),
            title: section.title.clone(),
            file: section.file.clone(),
            anchor: section.anchor.clone(),
            summary: section.summary.clone(),
            hash: sha256(content.as_bytes()),
            content,
        });
    }
    Ok(sections)
}

fn check_engine_contract(
    docs_root: &Path,
    capabilities: &HelicsCapabilities,
    manifest: &DocsManifest,
) -> Result<(), EngineResourceError> {
    let engine: EngineJson = read_json(&docs_root.join("catalog/engine.json"))?;
    if engine.engine_kind != capabilities.engine_kind
        || engine.engine_contract != capabilities.engine_contract
        || engine.engine_contract != manifest.engine_contract
        || engine.contract_version != manifest.contract_version
    {
        return Err(EngineResourceError::new(
            "helics_docs_contract_mismatch",
            "文档 engine 合同与发行二进制不一致",
        ));
    }
    if engine.case_schema.id != capabilities.case_schema.id
        || engine.case_schema.version != capabilities.case_schema.version
    {
        return Err(EngineResourceError::new(
            "helics_docs_contract_mismatch",
            "文档 case schema 与发行二进制不一致",
        ));
    }
    let declared: BTreeSet<_> = engine.capabilities.iter().map(String::as_str).collect();
    let binary: BTreeSet<_> = capabilities
        .capabilities
        .iter()
        .map(String::as_str)
        .collect();
    if declared != binary {
        return Err(EngineResourceError::new(
            "helics_docs_contract_mismatch",
            "文档能力集合与发行二进制不一致",
        ));
    }
    for role in &engine.roles {
        if !capabilities.roles.iter().any(|value| value == role) {
            return Err(EngineResourceError::new(
                "helics_docs_contract_mismatch",
                format!("文档声明的角色 {role} 不在发行二进制中"),
            ));
        }
    }
    if !engine.output_formats.iter().any(|value| value == "parquet") {
        return Err(EngineResourceError::new(
            "helics_docs_contract_mismatch",
            "文档未声明 parquet 输出",
        ));
    }
    Ok(())
}

fn load_cases(
    root: &Path,
    catalog: &Catalog,
    capabilities: &HelicsCapabilities,
) -> Result<Vec<HelicsCase>, EngineResourceError> {
    let mut declared = BTreeSet::new();
    let mut cases = Vec::new();
    for entry in &catalog.cases {
        if !declared.insert(entry.case_id.as_str()) {
            return Err(EngineResourceError::new(
                "helics_catalog_invalid",
                format!("catalog 案例重复：{}", entry.case_id),
            ));
        }
        validate_name(&entry.case_id)?;
        let case_root = root.join(&entry.case_id);
        let manifest_path = case_root.join("manifest.json");
        let bytes = fs::read(&manifest_path).map_err(|error| {
            EngineResourceError::new(
                "helics_case_missing",
                format!("读取 {} 失败：{error}", manifest_path.display()),
            )
        })?;
        let manifest_sha256 = sha256(&bytes);
        if manifest_sha256 != entry.manifest_sha256 {
            return Err(EngineResourceError::new(
                "helics_case_hash_mismatch",
                format!("{} manifest 哈希与 catalog 不一致", entry.case_id),
            ));
        }
        let manifest: CaseManifest = serde_json::from_slice(&bytes).map_err(|error| {
            EngineResourceError::new(
                "helics_case_invalid",
                format!("解析 {} 失败：{error}", manifest_path.display()),
            )
        })?;
        if manifest.schema_id != "psa-helics.case" || manifest.schema_version != 1 {
            return Err(EngineResourceError::new(
                "helics_case_schema_unsupported",
                format!("{} case schema 不匹配", entry.case_id),
            ));
        }
        if manifest.case_id != entry.case_id || manifest.study != entry.study {
            return Err(EngineResourceError::new(
                "helics_case_invalid",
                format!("{} manifest 身份与 catalog 不一致", entry.case_id),
            ));
        }
        if manifest.engine_contract != catalog.engine_contract {
            return Err(EngineResourceError::new(
                "helics_case_schema_unsupported",
                format!("{} engine contract 不匹配", entry.case_id),
            ));
        }
        if manifest.required_capabilities != entry.required_capabilities {
            return Err(EngineResourceError::new(
                "helics_case_invalid",
                format!("{} 能力声明与 catalog 不一致", entry.case_id),
            ));
        }
        for capability in &manifest.required_capabilities {
            if !capabilities
                .capabilities
                .iter()
                .any(|value| value == capability)
            {
                return Err(EngineResourceError::new(
                    "helics_capability_mismatch",
                    format!("{} 需要未实现能力 {capability}", entry.case_id),
                ));
            }
        }
        for platform in &manifest.platforms {
            if !capabilities.platforms.iter().any(|value| value == platform) {
                return Err(EngineResourceError::new(
                    "helics_capability_mismatch",
                    format!("{} 平台 {platform} 不受支持", entry.case_id),
                ));
            }
        }
        verify_case_files(&case_root, &manifest)?;
        let layout = case_layout(&case_root, &manifest)?;
        cases.push(HelicsCase {
            case_id: entry.case_id.clone(),
            study: entry.study.clone(),
            manifest_sha256,
            required_capabilities: entry.required_capabilities.clone(),
            platforms: entry.platforms.clone(),
            status: entry.status.clone(),
            variant: layout.variant,
            networks: layout.networks,
            microgrids: layout.microgrids,
            tick_count: layout.tick_count,
            step_s: layout.step_s,
            pcc_defaults: layout.pcc_defaults,
            root: case_root,
        });
    }
    let mut discovered = BTreeSet::new();
    for entry in fs::read_dir(root).map_err(EngineResourceError::io)? {
        let entry = entry.map_err(EngineResourceError::io)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "docs" || name == "catalog.json" || name == "README.md" {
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
    cases.sort_by(|left, right| left.case_id.cmp(&right.case_id));
    Ok(cases)
}

struct CaseLayout {
    variant: Option<String>,
    networks: Vec<String>,
    microgrids: Vec<String>,
    tick_count: Option<u32>,
    step_s: Option<f64>,
    pcc_defaults: Vec<HelicsPccDefault>,
}

#[derive(Deserialize)]
struct AssetsManifest {
    #[serde(default)]
    scenario: Option<AssetsScenario>,
    #[serde(default)]
    variants: Vec<AssetsVariant>,
}

#[derive(Deserialize)]
struct AssetsScenario {
    #[serde(default)]
    tick_count: Option<u32>,
    #[serde(default)]
    step_s: Option<f64>,
    #[serde(default)]
    microgrids: Vec<AssetsMicrogrid>,
}

#[derive(Deserialize)]
struct AssetsMicrogrid {
    id: String,
    #[serde(default)]
    pcc_bus: String,
    #[serde(default)]
    pcc_low_bus: String,
    #[serde(default)]
    interface_zb_r: f64,
    #[serde(default)]
    interface_zb_x: f64,
}

#[derive(Deserialize)]
struct AssetsVariant {
    id: String,
    #[serde(default)]
    partition: Vec<AssetsNetwork>,
}

#[derive(Deserialize)]
struct AssetsNetwork {
    id: String,
}

/// 解析案例选中的 QSTS 变体、网络和微电网；非 QSTS/非 QSTS 资产时返回空。
fn case_layout(
    case_root: &Path,
    manifest: &CaseManifest,
) -> Result<CaseLayout, EngineResourceError> {
    let mut layout = CaseLayout {
        variant: None,
        networks: Vec::new(),
        microgrids: Vec::new(),
        tick_count: None,
        step_s: None,
        pcc_defaults: Vec::new(),
    };
    if manifest.study != "qsts" {
        return Ok(layout);
    }
    let case_toml = fs::read_to_string(case_root.join("case.toml")).unwrap_or_default();
    let variant = case_toml
        .lines()
        .find_map(|line| {
            let line = line.trim();
            line.strip_prefix("variant")
                .and_then(|rest| rest.trim_start().strip_prefix('='))
                .map(|value| value.trim().trim_matches('"').to_string())
        })
        .filter(|value| !value.is_empty());
    let assets_path = manifest
        .files
        .iter()
        .find(|file| file.path.ends_with("assets/manifest.json"))
        .map(|file| file.path.clone())
        .unwrap_or_else(|| "assets/manifest.json".to_string());
    let assets: AssetsManifest = serde_json::from_slice(
        &fs::read(case_root.join(assets_path)).map_err(EngineResourceError::io)?,
    )
    .map_err(|error| {
        EngineResourceError::new(
            "helics_case_invalid",
            format!("解析资产 manifest 失败：{error}"),
        )
    })?;
    if let Some(scenario) = &assets.scenario {
        layout.tick_count = scenario.tick_count;
        layout.step_s = scenario.step_s;
        layout.microgrids = scenario
            .microgrids
            .iter()
            .map(|grid| grid.id.clone())
            .collect();
        layout.pcc_defaults = scenario
            .microgrids
            .iter()
            .map(|grid| HelicsPccDefault {
                microgrid: grid.id.clone(),
                distribution_bus: grid.pcc_bus.clone(),
                microgrid_bus: grid.pcc_low_bus.clone(),
                zb_r: grid.interface_zb_r,
                zb_x: grid.interface_zb_x,
            })
            .collect();
    }
    let selected = variant
        .as_deref()
        .and_then(|id| assets.variants.iter().find(|variant| variant.id == id))
        .or_else(|| assets.variants.first());
    if let Some(selected) = selected {
        layout.variant = Some(selected.id.clone());
        layout.networks = selected
            .partition
            .iter()
            .map(|network| network.id.clone())
            .collect();
    }
    Ok(layout)
}

fn verify_case_files(case_root: &Path, manifest: &CaseManifest) -> Result<(), EngineResourceError> {
    let mut declared = BTreeSet::new();
    for file in &manifest.files {
        validate_relative(&file.path)?;
        if !declared.insert(file.path.clone()) {
            return Err(EngineResourceError::new(
                "helics_case_invalid",
                format!("案例文件重复：{}", file.path),
            ));
        }
        let path = safe_join(case_root, &file.path)?;
        let metadata = fs::symlink_metadata(&path).map_err(|error| {
            EngineResourceError::new(
                "helics_case_missing",
                format!("{} 不可用：{error}", path.display()),
            )
        })?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(EngineResourceError::new(
                "helics_case_invalid",
                format!("{} 必须是普通文件", file.path),
            ));
        }
        let bytes = fs::read(&path).map_err(EngineResourceError::io)?;
        if bytes.len() as u64 != file.byte_size || sha256(&bytes) != file.sha256 {
            return Err(EngineResourceError::new(
                "helics_case_hash_mismatch",
                format!("{} 大小或哈希不一致", file.path),
            ));
        }
    }
    let mut actual = BTreeSet::new();
    collect_relative(case_root, case_root, &mut actual)?;
    actual.remove("manifest.json");
    if actual != declared {
        return Err(EngineResourceError::new(
            "helics_case_invalid",
            format!(
                "案例文件闭包不一致：未声明 {:?}，缺失 {:?}",
                actual.difference(&declared).collect::<Vec<_>>(),
                declared.difference(&actual).collect::<Vec<_>>()
            ),
        ));
    }
    Ok(())
}

fn collect_relative(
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

fn safe_join(root: &Path, relative: &str) -> Result<PathBuf, EngineResourceError> {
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

fn validate_relative(path: &str) -> Result<(), EngineResourceError> {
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

fn validate_name(value: &str) -> Result<(), EngineResourceError> {
    let mut chars = value.chars();
    let valid = chars
        .next()
        .is_some_and(|character| character.is_ascii_alphanumeric() || character == '_')
        && chars.all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        });
    if valid {
        Ok(())
    } else {
        Err(EngineResourceError::new(
            "helics_catalog_invalid",
            format!("非法案例 id：{value}"),
        ))
    }
}

fn extract_section(text: &str, anchor: &str) -> Option<String> {
    let marker = format!("[//]: # ({anchor})");
    let start = text.find(&marker)? + marker.len();
    let rest = &text[start..];
    let end = rest.find("\n[//]: # (").unwrap_or(rest.len());
    Some(rest[..end].trim().to_string())
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, EngineResourceError> {
    let bytes = fs::read(path).map_err(|error| {
        EngineResourceError::new(
            "helics_resource_missing",
            format!("读取 {} 失败：{error}", path.display()),
        )
    })?;
    serde_json::from_slice(&bytes).map_err(|error| {
        EngineResourceError::new(
            "helics_resource_invalid",
            format!("解析 {} 失败：{error}", path.display()),
        )
    })
}

fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
