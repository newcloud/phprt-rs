//! source.toml `[upstream]` 查询规则的构造与校验。
//!
//! 契约（docs/design/CATALOG-UPDATE.md 4.1）：
//! - `url`：访问哪个地址能拿到版本和下载连接列表；`{line}` 会被替换成线；
//! - `link`：从返回内容抽下载连接的正则，必须有命名组 `link`；
//! - `version`：从下载连接抽版本的正则，必须有命名组 `version`
//!   （`v2.1.33` 这类前缀在正则里过滤掉）；
//! - `join`（可选）：连接是相对地址时，拼成绝对地址的模板；源按线分目录时可再带
//!   `{line}`（此时 url 必须也有 `{line}`）。
//!
//! 线归属、稳定性过滤、版本比较不在规则里，在 Rust 侧（version.rs）。

use anyhow::{Result, anyhow, bail};
use regex::Regex;

/// 一个组件的上游查询规则。
#[derive(Debug, Clone)]
pub struct Script {
    pub component: String,
    /// 访问哪个地址；可能含 `{line}` 占位符。
    pub url: String,
    /// 从返回内容抽下载连接的正则（命名组 link）。
    pub link: Regex,
    /// 从下载连接抽版本的正则（命名组 version）；`link` 自带 `version` 组时
    /// 为 None（版本和连接从同一行一起提取，如 sqlite 的 PRODUCT 行）。
    pub version: Option<Regex>,
    /// 相对连接拼成绝对地址的模板；没有则连接本身是绝对地址。
    pub join: Option<String>,
}

impl Script {
    /// 从已经读出的字段构造规则；source.toml 的 `[upstream]` 走这套校验。
    pub fn from_upstream(
        component: &str,
        url: &str,
        link: &str,
        version: Option<&str>,
        join: Option<String>,
    ) -> Result<Self> {
        if component.trim().is_empty() {
            bail!("upstream 组件名不能为空");
        }
        let url = url.to_owned();
        let link = Regex::new(link).map_err(|_| anyhow!("{component} 的 link 不是合法正则"))?;
        require_group(&link, "link", component)?;
        let version = match version {
            Some(text) => {
                let regex =
                    Regex::new(text).map_err(|_| anyhow!("{component} 的 version 不是合法正则"))?;
                require_group(&regex, "version", component)?;
                Some(regex)
            }
            None => {
                // 没有 version 槽位时，版本必须和连接一起从 link 正则里抽出来。
                require_group(&link, "version", component)?;
                None
            }
        };
        if join.as_deref().is_some_and(|join| join.contains("{line}")) && !url.contains("{line}") {
            bail!("{component} 的 url 没有 {{line}}，join 里不能写 {{line}}");
        }
        check_placeholders(&url, &["line"], component, "url")?;
        if let Some(join) = &join {
            check_placeholders(join, &["link", "line"], component, "join")?;
        }
        Ok(Self {
            component: component.to_owned(),
            url,
            link,
            version,
            join,
        })
    }

    /// 把 `{line}` 替换成线；URL 不带占位符时忽略线。
    pub fn url_for(&self, line: Option<&str>) -> Result<String> {
        if self.url.contains("{line}") {
            let line = line
                .ok_or_else(|| anyhow!("{} 的 URL 带 {{line}}，但查询时没给线", self.component))?;
            Ok(self.url.replace("{line}", line))
        } else {
            Ok(self.url.clone())
        }
    }
}

/// 槽位里只认约定的占位符。写错的名字（如 `{verison}`）会原样留在下载地址里，
/// 所以在加载时报错，而不是等到查询时才暴露。
fn check_placeholders(value: &str, allowed: &[&str], component: &str, slot: &str) -> Result<()> {
    let mut rest = value;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            bail!("{component} 的 {slot} 里有没闭合的 {{：{value}");
        };
        let name = &after[..end];
        if !allowed.contains(&name) {
            let allowed = allowed
                .iter()
                .map(|name| format!("{{{name}}}"))
                .collect::<Vec<_>>()
                .join(" / ");
            bail!("{component} 的 {slot} 里有未知占位符 {{{name}}}；只认 {allowed}");
        }
        rest = &after[end + 1..];
    }
    Ok(())
}

fn require_group(regex: &Regex, group: &str, component: &str) -> Result<()> {
    regex
        .capture_names()
        .any(|name| name == Some(group))
        .then_some(())
        .ok_or_else(|| anyhow!("{component} 的正则必须有命名组 {group}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zlib() -> Script {
        Script::from_upstream(
            "zlib",
            "https://zlib.net/fossils/",
            r#"href="(?P<link>zlib-[0-9.]+\.tar\.gz)""#,
            Some(r"zlib-(?P<version>[0-9.]+)\.tar\.gz"),
            Some("https://zlib.net/fossils/{link}".to_owned()),
        )
        .unwrap()
    }

    #[test]
    fn parses_the_three_slots() {
        let script = zlib();
        assert_eq!(script.url, "https://zlib.net/fossils/");
        assert_eq!(
            script.join.as_deref(),
            Some("https://zlib.net/fossils/{link}")
        );
        assert!(script.url_for(None).unwrap().contains("fossils"));
    }

    #[test]
    fn link_and_version_regexes_agree_on_a_listing_row() {
        let script = zlib();
        let body = r#"<a href="zlib-1.3.2.tar.gz">zlib-1.3.2.tar.gz</a>"#;
        let link = script
            .link
            .captures(body)
            .and_then(|cap| cap.name("link"))
            .map(|m| m.as_str().to_owned())
            .unwrap();
        let version = script
            .version
            .as_ref()
            .unwrap()
            .captures(&link)
            .and_then(|cap| cap.name("version"))
            .map(|m| m.as_str().to_owned())
            .unwrap();
        assert_eq!(link, "zlib-1.3.2.tar.gz");
        assert_eq!(version, "1.3.2");
    }

    #[test]
    fn version_regex_can_strip_the_v_prefix() {
        let script = Script::from_upstream(
            "demo",
            "https://example.com/tags",
            r"(?P<link>v[0-9.]+)",
            Some(r"v(?P<version>[0-9.]+)"),
            None,
        )
        .unwrap();
        let version = script
            .version
            .as_ref()
            .unwrap()
            .captures("v2.1.33")
            .and_then(|cap| cap.name("version"))
            .map(|m| m.as_str().to_owned())
            .unwrap();
        assert_eq!(version, "2.1.33");
    }

    #[test]
    fn unknown_placeholder_in_join_is_rejected() {
        let err = Script::from_upstream(
            "demo",
            "https://example.com/",
            r#"(?P<link>[^"]+)"#,
            Some(r"(?P<version>[0-9.]+)"),
            Some("https://example.com/{verison}/{link}".to_owned()),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("{verison}"), "{err}");
    }

    #[test]
    fn unknown_placeholder_in_url_is_rejected() {
        let err = Script::from_upstream(
            "demo",
            "https://example.com/{verison}/",
            r#"(?P<link>[^"]+)"#,
            Some(r"(?P<version>[0-9.]+)"),
            None,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("{verison}"), "{err}");
    }

    #[test]
    fn unclosed_placeholder_is_rejected() {
        let err = Script::from_upstream(
            "demo",
            "https://example.com/{line/",
            r#"(?P<link>[^"]+)"#,
            Some(r"(?P<version>[0-9.]+)"),
            None,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("没闭合"), "{err}");
    }

    #[test]
    fn missing_named_groups_are_rejected() {
        assert!(
            Script::from_upstream(
                "demo",
                "https://example.com/",
                r#"(?P<href>[^"]+)"#,
                Some(r"(?P<version>[0-9.]+)"),
                None,
            )
            .is_err()
        );
    }

    #[test]
    fn join_line_requires_url_line() {
        assert!(
            Script::from_upstream(
                "demo",
                "https://example.com/",
                r#"href="(?P<link>x-[0-9.]+\.tar\.gz)""#,
                Some(r"x-(?P<version>[0-9.]+)\.tar\.gz"),
                Some("https://example.com/x/{line}/{link}".to_owned()),
            )
            .is_err()
        );
    }

    #[test]
    fn url_with_line_placeholder_requires_a_line() {
        let script = Script::from_upstream(
            "demo",
            "https://example.com/releases/index.php?json&version={line}",
            r#"(?P<link>[^"]+)"#,
            Some(r"(?P<version>[0-9.]+)"),
            None,
        )
        .unwrap();
        assert!(script.url_for(None).is_err());
        assert_eq!(
            script.url_for(Some("8.5")).unwrap(),
            "https://example.com/releases/index.php?json&version=8.5"
        );
    }
}
