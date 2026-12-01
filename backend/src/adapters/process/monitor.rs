//! 引擎运行期间的结果目录安全与容量监控。

use std::path::Path;
use std::time::Duration;

use crate::adapters::AdapterError;

use super::OutputLimits;
use super::result_scan::{ScanPhase, scan_result_dir};

pub(crate) fn scan_result_limits(
    result_dir: &Path,
    limits: OutputLimits,
    monitoring: bool,
) -> Result<(), AdapterError> {
    scan_result_dir(
        result_dir,
        limits,
        if monitoring {
            ScanPhase::Monitoring
        } else {
            ScanPhase::Final
        },
    )?;
    Ok(())
}

/// 报告目录允许受控子目录，但每层都拒绝软链接、特殊文件并累计同一容量预算。
pub(crate) fn scan_report_limits(
    report_dir: &Path,
    limits: OutputLimits,
) -> Result<(), AdapterError> {
    use crate::adapters::ErrorCategory;
    let invalid =
        |message: String| AdapterError::new("report_file_invalid", ErrorCategory::Io, message);
    let root_metadata =
        std::fs::symlink_metadata(report_dir).map_err(|error| invalid(error.to_string()))?;
    if root_metadata.file_type().is_symlink() {
        return Err(AdapterError::new(
            "report_symlink_rejected",
            ErrorCategory::Io,
            "报告目录禁止符号链接",
        ));
    }
    if !root_metadata.is_dir() {
        return Err(invalid("report-dir 必须是普通目录".into()));
    }
    let root = report_dir
        .canonicalize()
        .map_err(|error| invalid(error.to_string()))?;
    let mut pending = vec![root.clone()];
    let mut entries = 0_usize;
    let mut total = 0_u64;
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory).map_err(|error| invalid(error.to_string()))? {
            let entry = entry.map_err(|error| invalid(error.to_string()))?;
            entries = entries.saturating_add(1);
            // 目录也占用数量预算，避免无限空目录及过深递归。
            if entries > limits.max_files {
                return Err(super::result_scan::limit_error(
                    "report_file_limit",
                    "报告条目数超限",
                    entries as u64,
                    limits.max_files as u64,
                ));
            }
            let metadata = std::fs::symlink_metadata(entry.path())
                .map_err(|error| invalid(error.to_string()))?;
            if metadata.file_type().is_symlink() {
                return Err(AdapterError::new(
                    "report_symlink_rejected",
                    ErrorCategory::Io,
                    "报告目录禁止符号链接",
                ));
            }
            let path = entry
                .path()
                .canonicalize()
                .map_err(|error| invalid(error.to_string()))?;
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
                return Err(invalid("报告目录只允许普通文件和目录".into()));
            }
            if metadata.len() > limits.max_file_bytes {
                return Err(super::result_scan::limit_error(
                    "report_file_too_large",
                    "报告文件超过单文件限制",
                    metadata.len(),
                    limits.max_file_bytes,
                ));
            }
            total = total
                .checked_add(metadata.len())
                .ok_or_else(|| invalid("报告总量溢出".into()))?;
            if total > limits.max_total_bytes {
                return Err(super::result_scan::limit_error(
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

#[derive(Clone, Copy)]
pub(crate) struct MonitoredDirectory<'a> {
    pub path: &'a Path,
    pub limits: OutputLimits,
    pub report: bool,
}

pub(crate) async fn monitor_directories(
    directories: &[MonitoredDirectory<'_>],
) -> Result<(), AdapterError> {
    let mut interval = tokio::time::interval(Duration::from_millis(20));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        interval.tick().await;
        for directory in directories {
            if directory.report {
                scan_report_limits(directory.path, directory.limits)?;
            } else {
                scan_result_limits(directory.path, directory.limits, true)?;
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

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
        scan_report_limits(root.path(), limits).unwrap();
        assert_eq!(
            scan_report_limits(
                root.path(),
                OutputLimits {
                    max_files: 2,
                    ..limits
                }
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
                }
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
                }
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
            scan_report_limits(root.path(), limits).unwrap_err().code,
            "report_file_invalid"
        );
    }
}
