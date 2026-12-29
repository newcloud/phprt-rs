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

use std::collections::BTreeSet;

use anyhow::{Result, bail};

/// 三层 feature 共用的集合表达式。
///
/// 语法：`FeatureList := Item ("," Item)*`，`Item := NAME | "-" NAME | "-*"`。
/// 每一项都在本层 base（前一层的结果）上加减：`名字` 开，`-名字` 关，`-*` 先去掉 base
/// 的全部项（和它在列表里的位置无关）。清空写 `[-*]`，精确集合写 `[-*,a,b]`；不写表达式
/// 沿用 base。旧写法 `...` 和 `[]` 报错并给出新写法。这里只做语法和归一化，不检查
/// feature 名是否存在，也不判断可用性。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeatureExpr {
    /// 写了 `-*`：先清空 base。
    pub clear: bool,
    pub on: BTreeSet<String>,
    pub off: BTreeSet<String>,
}

impl FeatureExpr {
    /// 解析 state / CLI / bundle 已经切分好的 token 列表；空列表表示没写表达式。
    pub fn parse(items: &[String]) -> Result<Self> {
        let mut expr = Self::default();
        for raw in items {
            let item = raw.trim();
            if item.is_empty() {
                bail!("feature 列表里有空项");
            }
            if item == "[]" {
                bail!("feature 列表不再用 [] 表示清空；清空写 -*");
            }
            if item == "..." {
                bail!("feature 列表不再用 ...：每一项默认就在已有集合上加减，去掉 ... 即可");
            }
            if item.starts_with("..") {
                bail!("feature 列表里的 {item} 不合法");
            }
            if item == "-*" {
                if expr.clear {
                    bail!("feature 列表里 -* 只能写一次");
                }
                expr.clear = true;
                continue;
            }
            if item == "-" {
                bail!("feature 列表里的 - 后面缺少名字");
            }
            if let Some(name) = item.strip_prefix('-') {
                if name.contains('*') || name.starts_with("..") {
                    bail!("feature 列表里的 {item} 不合法；清空写 -*");
                }
                if expr.on.contains(name) {
                    bail!("feature 列表里不能同时开关 {name}");
                }
                expr.off.insert(name.to_owned());
            } else {
                if item.contains('*') {
                    bail!("feature 列表里的 {item} 不合法；清空写 -*");
                }
                if expr.off.contains(item) {
                    bail!("feature 列表里不能同时开关 {item}");
                }
                expr.on.insert(item.to_owned());
            }
        }
        Ok(expr)
    }

    /// 解析 `feature:[...]` 方括号里的列表：和 [`parse`](Self::parse) 相同，`[]` 报错。
    pub fn from_list(items: &[String]) -> Result<Self> {
        if items.is_empty() {
            bail!("feature:[] 不再表示清空；清空写 feature:[-*]");
        }
        Self::parse(items)
    }

    /// 没写表达式：求值就是 base。
    pub fn is_unset(&self) -> bool {
        !self.clear && self.on.is_empty() && self.off.is_empty()
    }

    /// 规范化 token 列表：`-*` 在最前，正项、负项各自按名字排序；没写表达式是空列表。
    pub fn to_tokens(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.clear {
            out.push("-*".to_owned());
        }
        out.extend(self.on.iter().cloned());
        out.extend(self.off.iter().map(|name| format!("-{name}")));
        out
    }

    /// 在 base 上求值。base 里的 `-名字` 表示默认关闭。
    pub fn eval(&self, base: &[String]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        if !self.clear {
            let base_off: BTreeSet<&str> = base
                .iter()
                .filter_map(|item| item.strip_prefix('-'))
                .collect();
            for item in base {
                if item.starts_with('-')
                    || base_off.contains(item.as_str())
                    || self.off.contains(item)
                    || out.contains(item)
                {
                    continue;
                }
                out.push(item.clone());
            }
        }
        for name in &self.on {
            if !out.contains(name) {
                out.push(name.clone());
            }
        }
        out
    }

    /// 把后一层（CLI）表达式合到前一层（state）上，得到要保存的表达式。
    ///
    /// 后层有 `-*` 时整体替换前层；否则后层的加减合到前层上，同名以后层为准。
    pub fn compose(&self, cli: &FeatureExpr) -> FeatureExpr {
        if cli.clear {
            return cli.clone();
        }
        let mut out = self.clone();
        for name in &cli.on {
            out.off.remove(name);
            out.on.insert(name.clone());
        }
        for name in &cli.off {
            out.on.remove(name);
            // 前层已经清空 base 时，关掉一个不在集合里的项不用记下来。
            if !out.clear || self.on.contains(name) {
                out.off.insert(name.clone());
            }
        }
        if out.clear {
            out.off.clear();
        }
        out
    }

    /// 把一个请求（组件的 `dep:NAME[...]`、产品 recipe 的 `deps`、bundle preset）合并进来。
    ///
    /// 和 [`compose`](Self::compose) 相同：同名以后写的为准。
    pub fn merge_delta(&mut self, delta: &FeatureExpr) {
        *self = self.compose(delta);
    }

    /// 多个消费者对同一依赖的请求：显式关闭优先，避免并集把关闭请求吃掉。
    ///
    /// 和 [`merge_delta`](Self::merge_delta) 的区别只在同名冲突：这里 `-名字`
    /// 一旦出现，后面的正项不会重新打开；用于组件 `dep:` / 产品 `deps`。
    pub fn merge_request(&mut self, delta: &FeatureExpr) {
        if delta.clear {
            self.clear = true;
            self.on.retain(|name| delta.on.contains(name));
        }
        for name in &delta.off {
            self.on.remove(name);
            self.off.insert(name.clone());
        }
        for name in &delta.on {
            if !self.off.contains(name) {
                self.on.insert(name.clone());
            }
        }
    }

    /// 表达式里显式写出的正项。
    pub fn explicit_on(&self) -> BTreeSet<String> {
        self.on.clone()
    }
}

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
    /// `component:NAME[f1,-f2]`：PHP 组件名 + 转给它的 feature。
    ComponentFeatures {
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
            SpecValue::DepFeatures { name, features }
            | SpecValue::ComponentFeatures { name, features } => {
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
    if matches!(key, "dep" | "component") {
        let Some(index) = value.find('[') else {
            let target = if key == "dep" {
                SpecValue::DepFeatures {
                    name: value.to_owned(),
                    features: Vec::new(),
                }
            } else {
                SpecValue::ComponentFeatures {
                    name: value.to_owned(),
                    features: Vec::new(),
                }
            };
            return Ok(target);
        };
        let Some(inner) = value[index + 1..].strip_suffix(']') else {
            // `dep:libcurl[ssl` 这类不完整写法留给语义层给出带组件名的错误。
            return Ok(SpecValue::Scalar(value.to_owned()));
        };
        let mut features = Vec::new();
        for raw in inner.split([',', '+']) {
            features.push(raw.trim().to_owned());
        }
        return Ok(if key == "dep" {
            SpecValue::DepFeatures {
                name: value[..index].trim().to_owned(),
                features,
            }
        } else {
            SpecValue::ComponentFeatures {
                name: value[..index].trim().to_owned(),
                features,
            }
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
        (SpecValue::DepFeatures { name: a, .. }, SpecValue::DepFeatures { name: b, .. })
        | (
            SpecValue::ComponentFeatures { name: a, .. },
            SpecValue::ComponentFeatures { name: b, .. },
        ) => a == b,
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

    fn feature(items: &[&str]) -> FeatureExpr {
        let owned: Vec<String> = items.iter().map(|item| (*item).to_owned()).collect();
        FeatureExpr::parse(&owned).unwrap()
    }

    fn eval(items: &[&str], base: &[&str]) -> Vec<String> {
        let base: Vec<String> = base.iter().map(|item| (*item).to_owned()).collect();
        feature(items).eval(&base)
    }

    #[test]
    fn feature_expression_parses_tokens() {
        let expr = feature(&["a", "-b", "-*"]);
        assert!(expr.clear);
        assert_eq!(expr.on, BTreeSet::from(["a".to_owned()]));
        assert_eq!(expr.off, BTreeSet::from(["b".to_owned()]));
        assert_eq!(expr.to_tokens(), ["-*", "a", "-b"]);
        assert!(feature(&[]).is_unset());
        assert_eq!(feature(&["-*"]).to_tokens(), ["-*"]);
    }

    #[test]
    fn feature_expression_rejects_bad_tokens() {
        for (items, needle) in [
            (vec!["..."], "不再用 ..."),
            (vec!["...", "a"], "不再用 ..."),
            (vec!["[]"], "不再用 [] 表示清空"),
            (vec![".."], "不合法"),
            (vec!["-"], "- 后面缺少名字"),
            (vec!["-...", "a"], "不合法"),
            (vec!["-*", "-*"], "-* 只能写一次"),
            (vec!["*"], "清空写 -*"),
            (vec!["-a*"], "清空写 -*"),
            (vec!["a", "-a"], "不能同时开关 a"),
        ] {
            let owned: Vec<String> = items.iter().map(|item| (*item).to_owned()).collect();
            let err = FeatureExpr::parse(&owned).unwrap_err().to_string();
            assert!(err.contains(needle), "{items:?}: {err}");
        }
        let err = FeatureExpr::from_list(&[]).unwrap_err().to_string();
        assert!(err.contains("feature:[-*]"), "{err}");
    }

    #[test]
    fn feature_expression_eval_adds_and_removes_on_base() {
        assert_eq!(eval(&[], &["a", "b"]), ["a", "b"]);
        assert_eq!(eval(&["c"], &["a", "b"]), ["a", "b", "c"]);
        assert_eq!(eval(&["-a"], &["a", "b"]), ["b"]);
        assert_eq!(eval(&["c", "-b"], &["a", "b"]), ["a", "c"]);
        assert_eq!(eval(&["-*"], &["a", "b"]), Vec::<String>::new());
        assert_eq!(eval(&["-*", "c"], &["a", "b"]), ["c"]);
        assert_eq!(eval(&["c", "-*"], &["a", "b"]), ["c"]);
        assert_eq!(eval(&[], &["a", "-b", "b"]), ["a"]);
    }

    #[test]
    fn feature_expression_compose_applies_later_layer() {
        // 后层加减合到前层，同名以后层为准。
        assert_eq!(
            feature(&["b"]).compose(&feature(&["a"])).to_tokens(),
            ["a", "b"]
        );
        assert_eq!(
            feature(&["-x"]).compose(&feature(&["x", "b"])).to_tokens(),
            ["b", "x"]
        );
        assert_eq!(
            feature(&["a"]).compose(&feature(&["-a"])).to_tokens(),
            ["-a"]
        );
        // 后层 -* 整体替换。
        assert_eq!(
            feature(&["a", "-b"])
                .compose(&feature(&["-*", "c"]))
                .to_tokens(),
            ["-*", "c"]
        );
        // 前层是精确集合：后层的加减落在这个集合上。
        assert_eq!(
            feature(&["-*", "a"]).compose(&feature(&["b"])).to_tokens(),
            ["-*", "a", "b"]
        );
        assert_eq!(
            feature(&["-*", "a"]).compose(&feature(&["-a"])).to_tokens(),
            ["-*"]
        );
        assert_eq!(
            feature(&["-*", "a"]).compose(&feature(&["-z"])).to_tokens(),
            ["-*", "a"]
        );
        // 后层没写：前层不变。
        assert_eq!(feature(&["a"]).compose(&feature(&[])).to_tokens(), ["a"]);
    }

    #[test]
    fn feature_expression_delta_keeps_base_and_later_wins() {
        let mut expr = FeatureExpr::default();
        expr.merge_delta(&feature(&["ssl"]));
        assert_eq!(expr.to_tokens(), ["ssl"]);
        expr.merge_delta(&feature(&["nghttp2", "-ssl"]));
        assert_eq!(expr.to_tokens(), ["nghttp2", "-ssl"]);
        expr.merge_delta(&feature(&["ssl"]));
        assert_eq!(expr.to_tokens(), ["nghttp2", "ssl"]);
    }

    #[test]
    fn feature_expression_request_keeps_explicit_disable() {
        let mut expr = FeatureExpr::default();
        expr.merge_request(&feature(&["ssl"]));
        expr.merge_request(&feature(&["-ssl"]));
        expr.merge_request(&feature(&["ssl"]));
        assert_eq!(expr.to_tokens(), ["-ssl"]);
    }
}
