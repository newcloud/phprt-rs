//! 构建选择的通用语法层。
//!
//! 只做一件事：把 `名字=属性:值,属性:值` 解析成结构化 AST。这里不认识组件、
//! 依赖、recipe 字段，也不做业务校验；语义解释由 `recipe` / `lock` 各自完成。
//!
//! 语法：
//!
//! ```text
//! SpecList := Spec (";" Spec)*
//! Spec     := NAME ["=" (Attr ("," Attr)* | 值)]
//! Attr     := KEY ":" VALUE
//! VALUE    := 标量 | "[" 列表 "]"
//! ```
//!
//! `;` 分隔多个 Spec，`,` 分隔同一 Spec 的属性，`[]` 内的逗号属于列表内容。
//! `--dep zlib=1.3` 这类没有 `属性:` 的旧写法解析成 [`Spec::bare`]，由语义层
//! 当作兼容简写处理。

use anyhow::{Result, bail};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpecList {
    pub specs: Vec<Spec>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spec {
    pub name: String,
    pub attributes: Vec<SpecAttribute>,
    /// `name=` 后面不是属性列表时整体保留的值；只有兼容简写会用到。
    pub bare: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecAttribute {
    pub key: String,
    pub value: SpecValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecValue {
    Scalar(String),
    List(Vec<String>),
    /// `dep:NAME[f1,-f2]`：依赖名 + 转给它的 feature。
    DepFeatures {
        name: String,
        features: Vec<String>,
    },
}

impl Spec {
    pub fn attribute(&self, key: &str) -> Option<&SpecAttribute> {
        self.attributes.iter().find(|attr| attr.key == key)
    }

    pub fn scalar(&self, key: &str) -> Option<&str> {
        match self.attribute(key).map(|attr| &attr.value) {
            Some(SpecValue::Scalar(value)) => Some(value),
            _ => None,
        }
    }

    /// 规范写法，用于导出和错误信息。
    pub fn render(&self) -> String {
        let mut text = self.name.clone();
        if let Some(bare) = &self.bare {
            text.push('=');
            text.push_str(bare);
            return text;
        }
        if self.attributes.is_empty() {
            return text;
        }
        text.push('=');
        let attrs: Vec<String> = self.attributes.iter().map(SpecAttribute::render).collect();
        text.push_str(&attrs.join(","));
        text
    }
}

impl SpecAttribute {
    pub fn render(&self) -> String {
        format!("{}:{}", self.key, self.value.render())
    }
}

impl SpecValue {
    pub fn render(&self) -> String {
        match self {
            SpecValue::Scalar(value) => value.clone(),
            SpecValue::List(items) => format!("[{}]", items.join(",")),
            SpecValue::DepFeatures { name, features } => {
                if features.is_empty() {
                    name.clone()
                } else {
                    format!("{name}[{}]", features.join(","))
                }
            }
        }
    }
}

/// 解析多个命令行值。重复参数和单个参数里的 `;` 结果一致。
pub fn parse_spec_list(args: &[String]) -> Result<SpecList> {
    let mut specs = Vec::new();
    for arg in args {
        specs.extend(parse_spec_text(arg)?);
    }
    Ok(SpecList { specs })
}

/// 解析一个命令行值，允许用 `;` 写多个 Spec。
pub fn parse_spec_text(text: &str) -> Result<Vec<Spec>> {
    let mut specs = Vec::new();
    for raw in split_top(text, ';')? {
        let part = raw.trim();
        if part.is_empty() {
            bail!("spec 列表 {text} 里有空的片段");
        }
        specs.push(parse_spec(part)?);
    }
    Ok(specs)
}

/// 解析单个 Spec。
pub fn parse_spec(text: &str) -> Result<Spec> {
    let text = text.trim();
    if text.is_empty() {
        bail!("spec 不能为空");
    }
    let Some(index) = find_top(text, &['=', ':']) else {
        // 没有 `=` 也没有 `:`：只有名字，例如 `--component curl`。
        return Ok(Spec {
            name: text.to_owned(),
            attributes: Vec::new(),
            bare: None,
        });
    };
    let name = text[..index].trim();
    if name.is_empty() {
        bail!("spec {text} 缺少名字");
    }
    let rest = &text[index + 1..];
    if rest.trim().is_empty() {
        return Ok(Spec {
            name: name.to_owned(),
            attributes: Vec::new(),
            bare: Some(String::new()),
        });
    }
    if !rest.contains(':') {
        // `--dep zlib=1.3` / `--dep zlib=zlib-ng-compat@2.3` 这类旧简写。
        return Ok(Spec {
            name: name.to_owned(),
            attributes: Vec::new(),
            bare: Some(rest.trim().to_owned()),
        });
    }

    let mut attributes: Vec<SpecAttribute> = Vec::new();
    for raw in split_top(rest, ',')? {
        let part = raw.trim();
        if part.is_empty() {
            bail!("spec {name} 里有空的片段");
        }
        let Some(index) = find_top(part, &[':']) else {
            bail!("spec {name} 里的片段 {part} 不是 属性:值 写法");
        };
        let key = part[..index].trim();
        if key.is_empty() {
            bail!("spec {name} 里的片段 {part} 缺少属性名");
        }
        let value = parse_value(key, part[index + 1..].trim())?;
        let attribute = SpecAttribute {
            key: key.to_owned(),
            value,
        };
        if let Some(previous) = attributes
            .iter()
            .find(|existing| same_attribute(existing, &attribute))
        {
            bail!("spec {name} 里重复出现了属性 {}", previous.render());
        }
        attributes.push(attribute);
    }
    Ok(Spec {
        name: name.to_owned(),
        attributes,
        bare: None,
    })
}

fn parse_value(key: &str, value: &str) -> Result<SpecValue> {
    if let Some(inner) = value.strip_prefix('[') {
        let Some(inner) = inner.strip_suffix(']') else {
            // 括号不配对的错误由 `split_top` 的深度计数统一报告；走到这里说明
            // 值本身不是列表，交给语义层报错。
            return Ok(SpecValue::Scalar(value.to_owned()));
        };
        let mut items = Vec::new();
        if !inner.trim().is_empty() {
            for raw in split_top(inner, ',')? {
                items.push(raw.trim().to_owned());
            }
        }
        return Ok(SpecValue::List(items));
    }
    if key == "dep" {
        let Some(index) = value.find('[') else {
            return Ok(SpecValue::DepFeatures {
                name: value.to_owned(),
                features: Vec::new(),
            });
        };
        let Some(inner) = value[index + 1..].strip_suffix(']') else {
            // `dep:libcurl[ssl` 这类不完整写法留给语义层给出带组件名的错误。
            return Ok(SpecValue::Scalar(value.to_owned()));
        };
        let mut features = Vec::new();
        for raw in inner.split([',', '+']) {
            features.push(raw.trim().to_owned());
        }
        return Ok(SpecValue::DepFeatures {
            name: value[..index].trim().to_owned(),
            features,
        });
    }
    Ok(SpecValue::Scalar(value.to_owned()))
}

/// `dep` 按依赖名区分，其他属性按属性名区分。
fn same_attribute(left: &SpecAttribute, right: &SpecAttribute) -> bool {
    if left.key != right.key {
        return false;
    }
    match (&left.value, &right.value) {
        (SpecValue::DepFeatures { name: a, .. }, SpecValue::DepFeatures { name: b, .. }) => a == b,
        _ => true,
    }
}

/// 找到顶层（不在 `[]` 内）的第一个分隔符。
fn find_top(text: &str, seps: &[char]) -> Option<usize> {
    let mut depth = 0usize;
    for (index, c) in text.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 && seps.contains(&c) => return Some(index),
            _ => {}
        }
    }
    None
}

/// 按顶层分隔符切分；`[]` 内的分隔符不参与切分。
fn split_top(text: &str, sep: char) -> Result<Vec<&str>> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (index, c) in text.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => {
                if depth == 0 {
                    bail!("{text} 里有多余的 ]");
                }
                depth -= 1;
            }
            _ if c == sep && depth == 0 => {
                parts.push(&text[start..index]);
                start = index + c.len_utf8();
            }
            _ => {}
        }
    }
    if depth != 0 {
        bail!("{text} 里缺少 ]");
    }
    parts.push(&text[start..]);
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(text: &str) -> Vec<Spec> {
        parse_spec_text(text).unwrap()
    }

    #[test]
    fn parses_name_only_spec() {
        let specs = list("curl");
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].name, "curl");
        assert!(specs[0].attributes.is_empty());
        assert!(specs[0].bare.is_none());
    }

    #[test]
    fn parses_scalar_and_list_attributes() {
        let specs = list("curl=mode:shared,dep:libcurl[ssl,nghttp2],feature:[http2]");
        let spec = &specs[0];
        assert_eq!(spec.scalar("mode"), Some("shared"));
        assert_eq!(
            spec.attribute("dep").map(|attr| &attr.value),
            Some(&SpecValue::DepFeatures {
                name: "libcurl".to_owned(),
                features: vec!["ssl".to_owned(), "nghttp2".to_owned()],
            })
        );
        assert_eq!(
            spec.attribute("feature").map(|attr| &attr.value),
            Some(&SpecValue::List(vec!["http2".to_owned()]))
        );
    }

    #[test]
    fn semicolon_splits_specs_and_equals_repeated_args() {
        let single =
            parse_spec_list(&["curl=mode:shared;gd=feature:[jpeg,webp]".to_owned()]).unwrap();
        let repeated = parse_spec_list(&[
            "curl=mode:shared".to_owned(),
            "gd=feature:[jpeg,webp]".to_owned(),
        ])
        .unwrap();
        assert_eq!(single, repeated);
        assert_eq!(single.specs.len(), 2);
    }

    #[test]
    fn commas_inside_brackets_do_not_split_attributes() {
        let specs = list("gd=feature:[jpeg,webp,freetype],mode:shared");
        let spec = &specs[0];
        assert_eq!(
            spec.attribute("feature").map(|attr| &attr.value),
            Some(&SpecValue::List(vec![
                "jpeg".to_owned(),
                "webp".to_owned(),
                "freetype".to_owned()
            ]))
        );
        assert_eq!(spec.scalar("mode"), Some("shared"));
    }

    #[test]
    fn empty_list_is_kept() {
        let specs = list("gd=feature:[]");
        assert_eq!(
            specs[0].attribute("feature").map(|attr| &attr.value),
            Some(&SpecValue::List(Vec::new()))
        );
    }

    #[test]
    fn reads_legacy_bare_value() {
        let specs = list("zlib=1.3");
        assert_eq!(specs[0].name, "zlib");
        assert_eq!(specs[0].bare.as_deref(), Some("1.3"));

        let specs = list("zlib=zlib-ng-compat@2.3");
        assert_eq!(specs[0].bare.as_deref(), Some("zlib-ng-compat@2.3"));
    }

    #[test]
    fn rejects_duplicate_attribute() {
        let err = parse_spec("curl=mode:shared,mode:static")
            .unwrap_err()
            .to_string();
        assert!(err.contains("重复出现了属性"), "{err}");
    }

    #[test]
    fn allows_two_different_dep_attributes() {
        let specs = list("curl=dep:libcurl[ssl],dep:zlib[-simd]");
        assert_eq!(specs[0].attributes.len(), 2);
    }

    #[test]
    fn rejects_duplicate_dep_attribute() {
        let err = parse_spec("curl=dep:libcurl[ssl],dep:libcurl[nghttp2]")
            .unwrap_err()
            .to_string();
        assert!(err.contains("重复出现了属性"), "{err}");
    }

    #[test]
    fn rejects_empty_name_and_unmatched_bracket() {
        let err = parse_spec("=mode:shared").unwrap_err().to_string();
        assert!(err.contains("缺少名字"), "{err}");

        let err = parse_spec("curl=feature:[jpeg").unwrap_err().to_string();
        assert!(err.contains("缺少 ]"), "{err}");
    }

    #[test]
    fn renders_canonical_text() {
        let specs = list("curl=mode:shared,dep:libcurl[ssl,nghttp2],feature:[]");
        assert_eq!(
            specs[0].render(),
            "curl=mode:shared,dep:libcurl[ssl,nghttp2],feature:[]"
        );
        assert_eq!(list("zlib=1.3")[0].render(), "zlib=1.3");
    }
}
