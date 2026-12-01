//! 子进程生命周期控制：并行读取双流、取消和进程组回收。

use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};

use tokio::process::Command;

use crate::adapters::{AdapterError, CapturedStream, ErrorCategory};

use super::OutputLimits;
use super::capture::capture_stream;
use super::monitor::{MonitoredDirectory, monitor_directories};

pub(crate) struct ProcessOutcome {
    pub status: ExitStatus,
    pub stdout: CapturedStream,
    pub stderr: CapturedStream,
}

pub(crate) async fn run_command(
    command: &mut Command,
    retained_limit: usize,
    monitored_result_dir: Option<(&Path, OutputLimits)>,
) -> Result<ProcessOutcome, AdapterError> {
    let directories = monitored_result_dir.map(|(path, limits)| MonitoredDirectory {
        path,
        limits,
        report: false,
    });
    run_command_monitored(command, retained_limit, directories.as_slice()).await
}

pub(crate) async fn run_command_monitored(
    command: &mut Command,
    retained_limit: usize,
    directories: &[MonitoredDirectory<'_>],
) -> Result<ProcessOutcome, AdapterError> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);

    let mut child = command.spawn().map_err(|error| {
        AdapterError::new(
            "spawn_failed",
            ErrorCategory::Io,
            format!("无法启动 tensoreval: {error}"),
        )
    })?;
    let pid = child.id();
    let stdout = child.stdout.take().ok_or_else(|| {
        AdapterError::new(
            "engine_output_unavailable",
            ErrorCategory::Io,
            "无法捕获 tensoreval stdout",
        )
    })?;
    let stderr = child.stderr.take().ok_or_else(|| {
        AdapterError::new(
            "engine_output_unavailable",
            ErrorCategory::Io,
            "无法捕获 tensoreval stderr",
        )
    })?;
    let stdout_task = tokio::spawn(capture_stream(stdout, retained_limit));
    let stderr_task = tokio::spawn(capture_stream(stderr, retained_limit));
    let cleanup_target = directories
        .iter()
        .map(|directory| directory.path.to_path_buf())
        .collect();
    let mut guard = ProcessGroupGuard::new(pid, cleanup_target);

    let wait_result = if !directories.is_empty() {
        tokio::select! {
            status = child.wait() => status.map_err(|error| AdapterError::new(
                "engine_wait_failed", ErrorCategory::Io, error.to_string())),
            monitor = monitor_directories(directories) => {
                match monitor {
                    Ok(()) => unreachable!("result monitor only returns on failure"),
                    Err(error) => Err(error),
                }
            }
        }
    } else {
        child.wait().await.map_err(|error| {
            AdapterError::new("engine_wait_failed", ErrorCategory::Io, error.to_string())
        })
    };

    let status = match wait_result {
        Ok(status) => status,
        Err(error) => {
            terminate_process_group(pid, &mut child).await;
            let stderr = join_capture(stderr_task)
                .await
                .unwrap_or_else(|_| CapturedStream::empty());
            let _ = join_capture(stdout_task).await;
            guard.cleanup();
            return Err(with_stderr(error, stderr));
        }
    };

    // 父进程退出并不代表同组角色退出；先关闭全部角色，才能可靠等待双流 EOF。
    kill_process_group(pid);
    let stdout = join_capture(stdout_task).await?;
    let stderr = join_capture(stderr_task).await?;
    guard.disarm();
    Ok(ProcessOutcome {
        status,
        stdout,
        stderr,
    })
}

async fn join_capture(
    task: tokio::task::JoinHandle<Result<CapturedStream, AdapterError>>,
) -> Result<CapturedStream, AdapterError> {
    task.await.map_err(|error| {
        AdapterError::new(
            "engine_output_read_failed",
            ErrorCategory::Io,
            error.to_string(),
        )
    })?
}

fn with_stderr(mut error: AdapterError, stderr: CapturedStream) -> AdapterError {
    let mut details = error
        .diagnostics
        .take()
        .map(|value| *value)
        .unwrap_or_else(|| serde_json::json!({}));
    if let Some(object) = details.as_object_mut() {
        object.insert(
            "stderr".into(),
            serde_json::to_value(stderr).expect("captured stream serializes"),
        );
    }
    error.with_diagnostics(details)
}

async fn terminate_process_group(pid: Option<u32>, child: &mut tokio::process::Child) {
    kill_process_group(pid);
    let _ = child.start_kill();
    let _ = child.wait().await;
}

fn kill_process_group(pid: Option<u32>) {
    #[cfg(unix)]
    if let Some(pid) = pid.and_then(|value| i32::try_from(value).ok()) {
        let _ = nix::sys::signal::kill(
            nix::unistd::Pid::from_raw(-pid),
            nix::sys::signal::Signal::SIGKILL,
        );
    }
}

struct ProcessGroupGuard {
    pid: Option<u32>,
    cleanup_target: Vec<PathBuf>,
    armed: bool,
}

impl ProcessGroupGuard {
    fn new(pid: Option<u32>, cleanup_target: Vec<PathBuf>) -> Self {
        Self {
            pid,
            cleanup_target,
            armed: true,
        }
    }

    fn cleanup(&mut self) {
        for path in &self.cleanup_target {
            let _ = std::fs::remove_dir_all(path);
        }
        self.armed = false;
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for ProcessGroupGuard {
    fn drop(&mut self) {
        if self.armed {
            kill_process_group(self.pid);
            for path in &self.cleanup_target {
                let _ = std::fs::remove_dir_all(path);
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::Duration;

    async fn parent_exit_reclaims_descendant(close_pipes: bool) {
        let root = tempfile::tempdir().unwrap();
        let pid_file = root.path().join("descendant.pid");
        let redirect = if close_pipes { ">/dev/null 2>&1" } else { "" };
        let mut command = Command::new("/bin/sh");
        command.arg("-c").arg(format!(
            "sleep 60 {redirect} & echo $! > '{}' ; exit 0",
            pid_file.display()
        ));
        let result = tokio::time::timeout(
            Duration::from_secs(2),
            run_command(&mut command, 1024, None),
        )
        .await;
        let pid = std::fs::read_to_string(pid_file)
            .unwrap()
            .trim()
            .to_string();
        let completed = result.is_ok();
        let inactive = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let state = std::fs::read_to_string(format!("/proc/{pid}/stat"));
                if state.is_err() || state.unwrap().rsplit_once(") ").unwrap().1.starts_with('Z') {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .is_ok();
        if !inactive {
            let _ = nix::sys::signal::kill(
                nix::unistd::Pid::from_raw(pid.parse().unwrap()),
                nix::sys::signal::Signal::SIGKILL,
            );
        }
        assert!(
            completed,
            "父进程退出后必须先终止持有双流的子进程，再等待 EOF"
        );
        assert!(inactive, "父进程退出后关闭双流的子进程也必须终止");
        assert!(result.unwrap().unwrap().status.success());
    }

    #[tokio::test]
    async fn parent_exit_reclaims_descendant_holding_pipes() {
        parent_exit_reclaims_descendant(false).await;
    }

    #[tokio::test]
    async fn parent_exit_reclaims_descendant_with_closed_pipes() {
        parent_exit_reclaims_descendant(true).await;
    }
}
