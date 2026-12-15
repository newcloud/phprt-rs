use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// 依赖工作区根部的会话文件名。
pub const FILE_NAME: &str = "build-session";

pub const BUILDING: &str = "building";
pub const SUCCESS: &str = "success";
pub const FAILED: &str = "failed";

pub const PENDING: &str = "pending";
pub const SKIPPED: &str = "skipped";

/// 依赖构会话：记录构建身份、整体状态、解压状态、实际命令步骤和日志路径。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub build_id: String,
    pub status: String,
    pub phase: String,
    pub extract: String,
    pub steps: Vec<Step>,
    pub log: String,
    /// 与 `<opt>/<包名>-<版本>-<short8>/build.json` 相同的构建记录内容。
    pub build: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Step {
    pub label: String,
    pub status: String,
}

impl Session {
    /// 新工作区的初始会话：所有步骤待执行，解压待执行。
    pub fn initial(build_id: &str, log: &str, labels: &[String], record: &str) -> Result<Self> {
        let build: serde_json::Value = serde_json::from_str(record)
            .with_context(|| format!("构建记录不是合法 JSON（{build_id}）"))?;
        Ok(Self {
            build_id: build_id.to_owned(),
            status: BUILDING.to_owned(),
            phase: "extract".to_owned(),
            extract: PENDING.to_owned(),
            steps: labels
                .iter()
                .map(|label| Step {
                    label: label.clone(),
                    status: PENDING.to_owned(),
                })
                .collect(),
            log: log.to_owned(),
            build,
        })
    }

    /// 所有步骤重置为待执行，用于重新解压后重建。
    pub fn reset_steps(&mut self) {
        for step in &mut self.steps {
            step.status = PENDING.to_owned();
        }
    }

    /// 步骤标签是否与本次实际命令一一对应；状态取值合法。
    pub fn steps_match(&self, labels: &[String]) -> bool {
        self.steps.len() == labels.len()
            && self.steps.iter().zip(labels).all(|(step, label)| {
                step.label == *label
                    && matches!(
                        step.status.as_str(),
                        PENDING | BUILDING | SUCCESS | FAILED | SKIPPED
                    )
            })
    }
}

/// 读取会话文件；缺失或 JSON 损坏都返回错误，由调用方按“不可复用”处理。
pub fn read(path: &Path) -> Result<Session> {
    let text = fs::read_to_string(path).with_context(|| format!("读不到 {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("解析不了 {}", path.display()))
}

/// 原子写入会话：先写同目录临时文件，再 rename 覆盖。
pub fn write(path: &Path, session: &Session) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("会话路径不合法: {}", path.display()))?;
    fs::create_dir_all(parent).with_context(|| format!("建不了 {}", parent.display()))?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(FILE_NAME);
    let tmp = parent.join(format!(".{name}.tmp-{}", std::process::id()));
    let text = serde_json::to_string_pretty(session)? + "\n";
    if let Err(err) = fs::write(&tmp, text) {
        let _ = fs::remove_file(&tmp);
        return Err(err).with_context(|| format!("写不到 {}", tmp.display()));
    }
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(err).with_context(|| format!("写不到 {}", path.display()));
    }
    Ok(())
}
