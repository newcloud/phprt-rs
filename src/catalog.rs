use anyhow::{Result, anyhow, bail};
use serde::Deserialize;
use std::collections::BTreeMap;

/// catalog 里的一个具体补丁：版本、下载地址和校验和。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Artifact {
    pub version: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub sha256: String,
}

/// 只读 Catalog：源码段 -> 版本线 -> 这条线的全部补丁，由 `SourceIndex` 合并 `source.toml` 得到。
///
/// 一条线对应一个数组，数组里是该线发布过的所有补丁；默认选择取其中最大的
/// 版本，顺序无关。`--lock` 和显式补丁按版本精确查找。
/// 这里不判断产品兼容性，也不存构建参数。
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub components: BTreeMap<String, BTreeMap<String, Vec<Artifact>>>,
}

impl Catalog {
    pub fn lines(&self, name: &str) -> Option<&BTreeMap<String, Vec<Artifact>>> {
        self.components.get(name)
    }

    /// 这条线默认用哪个补丁：数组里版本最大的那个。
    pub fn get(&self, name: &str, line: &str) -> Option<&Artifact> {
        self.lines(name)?
            .get(line)?
            .iter()
            .max_by(|left, right| phprt_upstream::compare(&left.version, &right.version))
    }

    /// 线里的一个具体补丁；找不到返回 None。
    pub fn artifact_for(&self, name: &str, line: &str, version: &str) -> Option<Artifact> {
        self.lines(name)?
            .get(line)?
            .iter()
            .find(|artifact| artifact.version == version)
            .cloned()
    }

    /// 目标写了补丁就用补丁，只写线时用这条线的最大补丁。
    pub fn product_version_for(
        &self,
        product: &str,
        series: &str,
        requested: &str,
    ) -> Result<String> {
        let spec = requested
            .strip_prefix(&format!("{product}@"))
            .unwrap_or(requested);
        let current = self
            .get(product, series)
            .ok_or_else(|| anyhow!("catalog 里没有 {product} {series}"))?;
        if spec == series {
            return Ok(current.version.clone());
        }
        self.artifact_for(product, series, spec)
            .map(|artifact| artifact.version)
            .ok_or_else(|| {
                anyhow!(
                    "catalog 里没有 {product} {spec}（{series} 线可用：{}）",
                    self.version_list(product, series)
                )
            })
    }

    /// 接受 `8.5`、`8.5.12`、`php@8.5.12`，返回系列。
    pub fn find_product_series(&self, product: &str, spec: &str) -> Result<String> {
        let spec = spec.strip_prefix(&format!("{product}@")).unwrap_or(spec);
        let lines = self
            .lines(product)
            .ok_or_else(|| anyhow::anyhow!("catalog 里没有产品 {product}"))?;

        if lines.contains_key(spec) {
            return Ok(spec.to_owned());
        }
        if let Some((series, _)) = lines
            .iter()
            .find(|(_, artifacts)| artifacts.iter().any(|artifact| artifact.version == spec))
        {
            return Ok(series.clone());
        }
        let available: Vec<String> = lines
            .iter()
            .map(|(series, artifacts)| {
                let versions: Vec<&str> = artifacts
                    .iter()
                    .map(|artifact| artifact.version.as_str())
                    .collect();
                format!("{series}（{}）", versions.join("/"))
            })
            .collect();
        bail!(
            "未知 {product} 版本 {spec}（可用：{}）",
            available.join(", ")
        )
    }

    fn version_list(&self, name: &str, line: &str) -> String {
        self.lines(name)
            .and_then(|lines| lines.get(line))
            .map(|artifacts| {
                artifacts
                    .iter()
                    .map(|artifact| artifact.version.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_else(|| "无".to_owned())
    }
}
