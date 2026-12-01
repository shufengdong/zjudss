//! 进程测试夹具的安全发布辅助函数。

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

pub(super) fn write_executable_fixture(path: &Path, source: &str) {
    // 文件只在独立写入进程内打开，避免其它并行 fork 继承可执行脚本的写句柄。
    // 等待写入进程退出后才允许执行，保证所有写句柄已关闭；不重试或串行化生产启动。
    let mut writer = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "fixture-writer"])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("启动夹具写入进程");
    let mut input = writer.stdin.take().expect("夹具写入进程 stdin");
    input
        .write_all(source.as_bytes())
        .expect("写入完整夹具脚本");
    drop(input);
    let output = writer.wait_with_output().expect("等待夹具写入进程退出");
    assert!(
        output.status.success(),
        "夹具发布失败：{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
