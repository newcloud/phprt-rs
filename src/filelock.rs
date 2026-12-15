use std::fs::{self, File};
use std::path::Path;

use anyhow::{Context, Result};

/// 获取排它文件锁；需要等待时先打印锁文件路径，再阻塞。
///
/// 使用操作系统文件锁：进程退出（包括崩溃、被 kill）时内核自动释放，
/// 残留的锁文件不影响下一次获取。
pub fn lock(path: &Path) -> Result<File> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("建不了 {}", parent.display()))?;
    }
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .with_context(|| format!("打不开 {}", path.display()))?;
    match file.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            println!("等待锁：{}", path.display());
            file.lock()
                .with_context(|| format!("锁不住 {}", path.display()))?;
        }
        Err(std::fs::TryLockError::Error(err)) => {
            return Err(err).with_context(|| format!("锁不住 {}", path.display()));
        }
    }
    Ok(file)
}
