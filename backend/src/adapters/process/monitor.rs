//! 引擎运行期间的结果目录安全与容量监控。

use std::path::Path;
use std::time::Duration;

use crate::adapters::{AdapterError, ErrorCategory};

use super::OutputLimits;
pub(crate) use super::result_scan::ScanPhase;
use super::result_scan::{limit_error, scan_result_dir};

/// 递归校验 HELICS 报告树的路径、文件类型与独立容量预算。
///
/// 运行中允许已枚举的临时子项因原生引擎删除或原子改名而消失。
/// 根目录和最终扫描仍严格校验；其他 I/O 错误及安全、容量拒绝立即失败。
pub(crate) fn scan_report_limits(
    report_dir: &Path,
    limits: OutputLimits,
    phase: ScanPhase,
) -> Result<(), AdapterError> {
    let root_metadata = std::fs::symlink_metadata(report_dir)
        .map_err(|error| invalid_report_file(error.to_string()))?;
    if root_metadata.file_type().is_symlink() {
        return Err(AdapterError::new(
            "report_symlink_rejected",
            ErrorCategory::Io,
            "报告目录禁止符号链接",
        ));
    }
    if !root_metadata.is_dir() {
        return Err(invalid_report_file("report-dir 必须是普通目录"));
    }
    let root = report_dir
        .canonicalize()
        .map_err(|error| invalid_report_file(error.to_string()))?;
    let mut pending = vec![root.clone()];
    let mut entries = 0_usize;
    let mut total = 0_u64;
    while let Some(directory) = pending.pop() {
        let children = if directory == root {
            Some(
                std::fs::read_dir(&directory)
                    .map_err(|error| invalid_report_file(error.to_string()))?,
            )
        } else {
            report_child(std::fs::read_dir(&directory), phase)?
        };
        let Some(children) = children else { continue };
        for entry in children {
            let Some(entry) = report_child(entry, phase)? else {
                continue;
            };
            entries = entries.saturating_add(1);
            // 目录也占用数量预算，避免无限空目录及过深递归。
            if entries > limits.max_files {
                return Err(limit_error(
                    "report_file_limit",
                    "报告条目数超限",
                    entries as u64,
                    limits.max_files as u64,
                ));
            }
            let entry_path = entry.path();
            let Some(metadata) = report_child(std::fs::symlink_metadata(&entry_path), phase)?
            else {
                continue;
            };
            if metadata.file_type().is_symlink() {
                return Err(AdapterError::new(
                    "report_symlink_rejected",
                    ErrorCategory::Io,
                    "报告目录禁止符号链接",
                ));
            }
            let Some(path) = report_child(entry_path.canonicalize(), phase)? else {
                continue;
            };
            if !path.starts_with(&root) {
                return Err(AdapterError::new(
                    "report_path_escape",
                    ErrorCategory::Io,
                    "报告文件逃逸 report-dir",
                ));
            }
            if metadata.is_dir() {
                pending.push(path);
                continue;
            }
            if !metadata.is_file() {
                return Err(invalid_report_file("报告目录只允许普通文件和目录"));
            }
            if metadata.len() > limits.max_file_bytes {
                return Err(limit_error(
                    "report_file_too_large",
                    "报告文件超过单文件限制",
                    metadata.len(),
                    limits.max_file_bytes,
                ));
            }
            total = total
                .checked_add(metadata.len())
                .ok_or_else(|| invalid_report_file("报告总量溢出"))?;
            if total > limits.max_total_bytes {
                return Err(limit_error(
                    "report_total_too_large",
                    "报告总大小超限",
                    total,
                    limits.max_total_bytes,
                ));
            }
        }
    }
    Ok(())
}

fn invalid_report_file(message: impl Into<String>) -> AdapterError {
    AdapterError::new("report_file_invalid", ErrorCategory::Io, message)
}

/// 只用于报告子项的读取。引擎可能在枚举与读取之间删除握手文件或改名暂存清单；
/// 这一竞态只在运行期被容忍，最终扫描仍要求所有已枚举项存在。
fn report_child<T>(
    result: std::io::Result<T>,
    phase: ScanPhase,
) -> Result<Option<T>, AdapterError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error)
            if phase == ScanPhase::Monitoring && error.kind() == std::io::ErrorKind::NotFound =>
        {
            Ok(None)
        }
        Err(error) => Err(invalid_report_file(error.to_string())),
    }
}

/// 结果目录只允许普通文件；报告目录允许递归布局，并使用独立预算。
#[derive(Clone, Copy)]
pub(crate) enum MonitoredDirectory<'a> {
    Results {
        path: &'a Path,
        limits: OutputLimits,
    },
    Report {
        path: &'a Path,
        limits: OutputLimits,
    },
}

impl<'a> MonitoredDirectory<'a> {
    /// 子进程失败或取消时统一清理两类尚未发布的目录。
    pub(crate) fn path(self) -> &'a Path {
        match self {
            Self::Results { path, .. } | Self::Report { path, .. } => path,
        }
    }
}

pub(crate) async fn monitor_directories(
    directories: &[MonitoredDirectory<'_>],
) -> Result<(), AdapterError> {
    let mut interval = tokio::time::interval(Duration::from_millis(20));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        interval.tick().await;
        for directory in directories {
            match *directory {
                MonitoredDirectory::Results { path, limits } => {
                    scan_result_dir(path, limits, ScanPhase::Monitoring)?;
                }
                MonitoredDirectory::Report { path, limits } => {
                    scan_report_limits(path, limits, ScanPhase::Monitoring)?;
                }
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn report_monitor_tolerates_vanished_children_only_during_execution() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("temporary-manifest.json");
        std::fs::write(&path, "{}").unwrap();
        let entry = std::fs::read_dir(root.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap();
        std::fs::rename(&path, root.path().join("manifest.json")).unwrap();
        assert!(
            report_child(
                std::fs::symlink_metadata(entry.path()),
                ScanPhase::Monitoring
            )
            .unwrap()
            .is_none()
        );
        assert_eq!(
            report_child(entry.path().canonicalize(), ScanPhase::Final)
                .unwrap_err()
                .code,
            "report_file_invalid"
        );
        let limits = OutputLimits {
            max_files: 1,
            max_file_bytes: 10,
            max_total_bytes: 10,
        };
        scan_report_limits(root.path(), limits, ScanPhase::Final).unwrap();
        assert!(scan_report_limits(&path, limits, ScanPhase::Monitoring).is_err());
    }

    #[test]
    fn report_tree_enforces_independent_recursive_limits_and_file_types() {
        let root = tempfile::tempdir().unwrap();
        let nested = root.path().join("nested");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("a.log"), [0_u8; 4]).unwrap();
        std::fs::write(nested.join("b.log"), [0_u8; 4]).unwrap();
        let limits = OutputLimits {
            max_files: 3,
            max_file_bytes: 4,
            max_total_bytes: 8,
        };
        scan_report_limits(root.path(), limits, ScanPhase::Final).unwrap();
        assert_eq!(
            scan_report_limits(
                root.path(),
                OutputLimits {
                    max_files: 2,
                    ..limits
                },
                ScanPhase::Final
            )
            .unwrap_err()
            .code,
            "report_file_limit"
        );
        assert_eq!(
            scan_report_limits(
                root.path(),
                OutputLimits {
                    max_file_bytes: 3,
                    ..limits
                },
                ScanPhase::Final
            )
            .unwrap_err()
            .code,
            "report_file_too_large"
        );
        assert_eq!(
            scan_report_limits(
                root.path(),
                OutputLimits {
                    max_total_bytes: 7,
                    ..limits
                },
                ScanPhase::Final
            )
            .unwrap_err()
            .code,
            "report_total_too_large"
        );
        std::fs::remove_file(nested.join("b.log")).unwrap();
        let path =
            std::ffi::CString::new(nested.join("fifo").as_os_str().as_encoded_bytes()).unwrap();
        #[cfg(unix)]
        unsafe {
            assert_eq!(nix::libc::mkfifo(path.as_ptr(), 0o600), 0);
        }
        assert_eq!(
            scan_report_limits(root.path(), limits, ScanPhase::Final)
                .unwrap_err()
                .code,
            "report_file_invalid"
        );
    }
}
