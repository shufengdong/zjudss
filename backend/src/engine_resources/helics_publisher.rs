//! HELICS 快照的完整依赖校验、原子发布和路径重定位。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::tree::{hash_bytes, hash_file, safe_file};
use super::{EngineResourceError, HelicsResourceSnapshot};

const SOURCE: &str = "source";

struct Staging(PathBuf);

impl Staging {
    fn new(parent: &Path) -> Result<Self, EngineResourceError> {
        let mut nonce = [0_u8; 16];
        getrandom::fill(&mut nonce).map_err(|error| invalid(error.to_string()))?;
        let path = parent.join(format!(".helics-snapshot-{}", hex::encode(nonce)));
        fs::create_dir(&path).map_err(EngineResourceError::io)?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Fingerprint {
    byte_size: u64,
    sha256: String,
}

#[derive(Deserialize)]
struct Manifest {
    files: Vec<ManifestFile>,
}

#[derive(Deserialize)]
struct ManifestFile {
    path: String,
    #[serde(flatten)]
    fingerprint: Fingerprint,
}

pub(super) fn publish_snapshot(
    snapshot: &mut HelicsResourceSnapshot,
    data_dir: &Path,
) -> Result<PathBuf, EngineResourceError> {
    // 始终从已保存的身份锚点恢复预期集合，不能把变化后的源字节当作旧身份。
    let inventory = source_inventory(snapshot)?;
    verify_source(snapshot, &inventory)?;
    let parent = data_dir.join("helics-resources");
    fs::create_dir_all(&parent).map_err(EngineResourceError::io)?;
    let parent = parent.canonicalize().map_err(EngineResourceError::io)?;
    let destination = parent.join(&snapshot.id);
    let metadata = snapshot_metadata(snapshot, &destination, &inventory)?;
    if fs::symlink_metadata(&destination).is_ok() {
        verify_published(&destination, &inventory, &metadata)?;
    } else {
        let staging = Staging::new(&parent)?;
        let frozen_root = staging.path().join(SOURCE);
        fs::create_dir_all(&frozen_root).map_err(EngineResourceError::io)?;
        for (relative, fingerprint) in &inventory {
            let (source_root, source_relative) = source_location(snapshot, relative)?;
            let source = safe_file(source_root, source_relative)?;
            let target = frozen_root.join(relative);
            fs::create_dir_all(target.parent().expect("资源文件有父目录"))
                .map_err(EngineResourceError::io)?;
            fs::copy(&source, &target).map_err(EngineResourceError::io)?;
            verify_file(&frozen_root, relative, fingerprint)?;
        }
        fs::write(staging.path().join("manifest.json"), &metadata)
            .map_err(EngineResourceError::io)?;
        verify_published(staging.path(), &inventory, &metadata)?;
        if let Err(error) = fs::rename(staging.path(), &destination) {
            // 其他启动进程可能已原子发布相同身份；只有完整验证通过才允许复用。
            if fs::symlink_metadata(&destination).is_err() {
                return Err(EngineResourceError::io(error));
            }
        }
        verify_published(&destination, &inventory, &metadata)?;
    }
    snapshot.root = destination.join(SOURCE).join("dss/helics");
    snapshot.docs_root = destination.join(SOURCE).join("dss/docs");
    for case in &mut snapshot.cases {
        case.root = snapshot.root.join(&case.case_id);
    }
    Ok(destination.join("manifest.json"))
}

fn source_inventory(
    snapshot: &HelicsResourceSnapshot,
) -> Result<BTreeMap<String, Fingerprint>, EngineResourceError> {
    require_directory(&snapshot.root)?;
    require_directory(&snapshot.docs_root)?;
    let mut inventory = BTreeMap::new();
    add_anchor(
        &snapshot.root,
        "catalog.json",
        "dss/helics/catalog.json",
        &snapshot.catalog_sha256,
        &mut inventory,
    )?;
    let docs = add_anchor(
        &snapshot.docs_root,
        "catalog/helics-manifest.json",
        "dss/docs/catalog/helics-manifest.json",
        &snapshot.docs_manifest_sha256,
        &mut inventory,
    )?;
    add_dependencies(&snapshot.docs_root, "dss/docs", &docs, &mut inventory)?;
    for case in &snapshot.cases {
        let manifest = add_anchor(
            &snapshot.root,
            &format!("{}/manifest.json", case.case_id),
            &format!("dss/helics/{}/manifest.json", case.case_id),
            &case.manifest_sha256,
            &mut inventory,
        )?;
        add_dependencies(
            &snapshot.root.join(&case.case_id),
            &format!("dss/helics/{}", case.case_id),
            &manifest,
            &mut inventory,
        )?;
    }
    Ok(inventory)
}

fn source_location<'a>(
    snapshot: &'a HelicsResourceSnapshot,
    relative: &'a str,
) -> Result<(&'a Path, &'a str), EngineResourceError> {
    if let Some(relative) = relative.strip_prefix("dss/helics/") {
        return Ok((&snapshot.root, relative));
    }
    if let Some(relative) = relative.strip_prefix("dss/docs/") {
        return Ok((&snapshot.docs_root, relative));
    }
    Err(invalid(format!("未知资源根：{relative}")))
}

fn add_anchor(
    root: &Path,
    relative: &str,
    key: &str,
    expected_hash: &str,
    inventory: &mut BTreeMap<String, Fingerprint>,
) -> Result<Vec<u8>, EngineResourceError> {
    let bytes = fs::read(safe_file(root, relative)?).map_err(EngineResourceError::io)?;
    if hash_bytes(&bytes) != expected_hash {
        return Err(invalid(format!("身份文件已变化：{relative}")));
    }
    insert_file(
        inventory,
        key.to_owned(),
        Fingerprint {
            byte_size: bytes.len() as u64,
            sha256: expected_hash.to_owned(),
        },
    )?;
    Ok(bytes)
}

fn add_dependencies(
    root: &Path,
    prefix: &str,
    bytes: &[u8],
    inventory: &mut BTreeMap<String, Fingerprint>,
) -> Result<(), EngineResourceError> {
    let manifest: Manifest = serde_json::from_slice(bytes)
        .map_err(|error| invalid(format!("依赖 manifest 无效：{error}")))?;
    for file in manifest.files {
        let relative = format!("{prefix}/{}", file.path);
        if file.path.is_empty()
            || file.path.contains('\\')
            || Path::new(&file.path).is_absolute()
            || Path::new(&file.path)
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return Err(invalid(format!("非法依赖路径：{}", file.path)));
        }
        safe_file(root, &file.path)?;
        insert_file(inventory, relative, file.fingerprint)?;
    }
    Ok(())
}

fn insert_file(
    inventory: &mut BTreeMap<String, Fingerprint>,
    relative: String,
    fingerprint: Fingerprint,
) -> Result<(), EngineResourceError> {
    if inventory.insert(relative.clone(), fingerprint).is_some() {
        return Err(invalid(format!("依赖重复：{relative}")));
    }
    Ok(())
}

fn verify_source(
    snapshot: &HelicsResourceSnapshot,
    inventory: &BTreeMap<String, Fingerprint>,
) -> Result<(), EngineResourceError> {
    for (relative, fingerprint) in inventory {
        let (root, path) = source_location(snapshot, relative)?;
        verify_file(root, path, fingerprint)?;
    }
    // 与加载使用相同的发布目录边界。原生示例和开发附件不进入快照，
    // 每个应用案例内部仍必须保持精确的文件闭包。
    let declared = snapshot
        .cases
        .iter()
        .map(|case| case.case_id.as_str())
        .collect();
    super::helics_tree::verify_catalog_root(&snapshot.root, &declared)?;
    let mut actual = BTreeSet::from(["catalog.json".to_owned()]);
    for case in &snapshot.cases {
        collect_files(&snapshot.root, &case.root, &mut actual)?;
    }
    let expected: BTreeSet<String> = inventory
        .keys()
        .filter_map(|relative| relative.strip_prefix("dss/helics/"))
        .map(str::to_owned)
        .collect();
    if actual != expected {
        return Err(invalid("源案例文件闭包已变化"));
    }
    Ok(())
}

fn verify_file(
    root: &Path,
    relative: &str,
    expected: &Fingerprint,
) -> Result<(), EngineResourceError> {
    let path = safe_file(root, relative)?;
    if fs::metadata(&path).map_err(EngineResourceError::io)?.len() != expected.byte_size
        || hash_file(&path)? != expected.sha256
    {
        return Err(invalid(format!("资源字节已变化：{relative}")));
    }
    Ok(())
}

fn snapshot_metadata(
    snapshot: &HelicsResourceSnapshot,
    destination: &Path,
    inventory: &BTreeMap<String, Fingerprint>,
) -> Result<Vec<u8>, EngineResourceError> {
    serde_json::to_vec_pretty(&serde_json::json!({
        "schema_id": "psa-helics.zjudss-snapshot",
        "schema_version": 1,
        "id": snapshot.id,
        "root": destination.join(SOURCE).join("dss/helics"),
        "docsRoot": destination.join(SOURCE).join("dss/docs"),
        "catalog_sha256": snapshot.catalog_sha256,
        "docs_manifest_sha256": snapshot.docs_manifest_sha256,
        "engine_kind": snapshot.engine_kind,
        "engine_contract": snapshot.engine_contract,
        "cases": snapshot.cases,
        "sections": snapshot.sections.iter().map(|section| serde_json::json!({
            "id": section.id, "title": section.title, "file": section.file, "hash": section.hash,
        })).collect::<Vec<_>>(),
        "files": inventory,
    }))
    .map_err(|error| invalid(error.to_string()))
}

fn verify_published(
    destination: &Path,
    inventory: &BTreeMap<String, Fingerprint>,
    metadata: &[u8],
) -> Result<(), EngineResourceError> {
    require_directory(destination)?;
    let actual_metadata =
        fs::read(safe_file(destination, "manifest.json")?).map_err(EngineResourceError::io)?;
    if actual_metadata != metadata {
        return Err(invalid("已发布身份或文件清单不一致"));
    }
    let mut actual = BTreeSet::new();
    collect_files(destination, destination, &mut actual)?;
    let mut expected: BTreeSet<String> = inventory
        .keys()
        .map(|relative| format!("{SOURCE}/{relative}"))
        .collect();
    expected.insert("manifest.json".into());
    if actual != expected {
        return Err(invalid("已发布资源文件闭包不一致"));
    }
    for (relative, fingerprint) in inventory {
        verify_file(destination, &format!("{SOURCE}/{relative}"), fingerprint)?;
    }
    Ok(())
}

fn require_directory(path: &Path) -> Result<(), EngineResourceError> {
    let metadata = fs::symlink_metadata(path).map_err(EngineResourceError::io)?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(invalid(format!("资源根必须是普通目录：{}", path.display())));
    }
    Ok(())
}

fn collect_files(
    root: &Path,
    directory: &Path,
    files: &mut BTreeSet<String>,
) -> Result<(), EngineResourceError> {
    require_directory(directory)?;
    for entry in fs::read_dir(directory).map_err(EngineResourceError::io)? {
        let entry = entry.map_err(EngineResourceError::io)?;
        let file_type = entry.file_type().map_err(EngineResourceError::io)?;
        let path = entry.path();
        if file_type.is_dir() {
            collect_files(root, &path, files)?;
        } else if file_type.is_file() {
            files.insert(super::tree::portable_relative(root, &path)?);
        } else {
            return Err(invalid(format!(
                "资源只允许普通文件和目录：{}",
                path.display()
            )));
        }
    }
    Ok(())
}

fn invalid(message: impl Into<String>) -> EngineResourceError {
    EngineResourceError::new("helics_snapshot_invalid", message)
}
