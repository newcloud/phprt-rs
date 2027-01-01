use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use phprt_source::Source;

use crate::build::DepPlan;
use crate::layout;
use crate::recipe::Target;

/// 从求解结果生成清单：产品本体、依赖库、外部组件。
/// bundled 组件的源码在产品 tarball 里，不单独下载或解压。
pub fn collect(
    product: Option<&Target>,
    requested_target: &str,
    order: &[&Target],
    root: &Path,
    cache: &Path,
    plan: Option<&DepPlan>,
) -> Result<Vec<Source>> {
    let mut sources = Vec::new();
    let mut seen: BTreeMap<PathBuf, String> = BTreeMap::new();
    let opt = layout::opt_dir(root);

    for target in order {
        if !layout::downloadable(target) || target.url.is_empty() {
            continue;
        }
        let archive = layout::archive_path(cache, target.cache_key(), &target.url)
            .ok_or_else(|| anyhow::anyhow!("无法从 URL 得到缓存文件名: {}", target.url))?;
        let file_name = archive
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("?")
            .to_owned();
        if let Some(previous) = seen.insert(archive.clone(), target.url.clone())
            && previous != target.url
        {
            bail!(
                "缓存文件名冲突: {file_name}（{previous} 和 {}）",
                target.url
            );
        }
        if target.kind == crate::recipe::Kind::Dep
            && let Some(plan) = plan
        {
            for variant in crate::variant::variants_of(plan.requests(), &target.name) {
                if let Some(source) = plan.dep_source(&target.name, variant) {
                    sources.push(source.clone());
                }
            }
            continue;
        }
        // 预编译工具直接解压到安装前缀，不再保留单独的源码目录。
        let unpack_display = if target.kind == crate::recipe::Kind::Tool && target.prebuilt {
            // 前缀带签名：从 plan 取；`--downloads` 没有 plan，不解压。
            let Some(prefix) =
                plan.and_then(|plan| plan.tool_prefix(&target.name, &target.version))
            else {
                continue;
            };
            layout::display_path(root, prefix)
        } else if target.kind == crate::recipe::Kind::Tool {
            layout::tool_build_dir(target)
        } else if target.kind == crate::recipe::Kind::Dep {
            layout::dep_source_dir(target, layout::BUILD_ID_PLACEHOLDER, &opt)
        } else {
            let product = product
                .ok_or_else(|| anyhow::anyhow!("{} 需要产品节点才能确定源码目录", target.id()))?;
            layout::build_dir_of(requested_target, product, target, &opt)
        };
        sources.push(Source {
            label: layout::label(target.kind).to_owned(),
            name: target.name.clone(),
            version: target.version.clone(),
            url: target.url.clone(),
            sha256: target.sha256.clone(),
            archive,
            unpack: root.join(&unpack_display),
            unpack_display,
            rebuild_fresh: target.rebuild_fresh(),
        });
    }
    Ok(sources)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::Kind;

    fn target(kind: Kind, name: &str, url: &str) -> Target {
        Target {
            kind,
            name: name.into(),
            url: url.into(),
            ..Target::default()
        }
    }

    fn product() -> Target {
        Target {
            kind: Kind::Product,
            name: "php".into(),
            version: "8.5.12".into(),
            series: "8.5".into(),
            ..Target::default()
        }
    }

    #[test]
    fn archives_are_grouped_by_item_name() {
        let root = Path::new("/root");
        let cache = Path::new("/cache");
        let avif = target(
            Kind::Dep,
            "libavif",
            "https://example.com/avif/archive/v1.3.0.tar.gz",
        );
        let uhdr = target(
            Kind::Dep,
            "libultrahdr",
            "https://example.com/uhdr/archive/v1.3.0.tar.gz",
        );

        let sources = collect(Some(&product()), "php", &[&avif, &uhdr], root, cache, None).unwrap();
        assert_eq!(sources[0].archive, cache.join("libavif/v1.3.0.tar.gz"));
        assert_eq!(sources[1].archive, cache.join("libultrahdr/v1.3.0.tar.gz"));
    }

    #[test]
    fn provider_uses_its_package_name_for_the_shared_source_dir() {
        let root = Path::new("/root");
        let cache = Path::new("/cache");
        let mut zlib = target(
            Kind::Dep,
            "zlib",
            "https://github.com/zlib-ng/zlib-ng/archive/refs/tags/2.3.3.tar.gz",
        );
        zlib.package = "zlib-ng-compat".into();
        zlib.catalog = "zlib-ng".into();

        let sources = collect(Some(&product()), "php", &[&zlib], root, cache, None).unwrap();
        // 缓存和版本按源码段，构建目录按包，且跨产品共享。
        assert_eq!(sources[0].archive, cache.join("zlib-ng/2.3.3.tar.gz"));
        let scope = layout::opt_scope(&layout::opt_dir(root));
        assert_eq!(
            sources[0].unpack,
            root.join(format!(
                ".phprt/build/deps/src/zlib-ng-compat/2.3.3-build_id-{scope}/src"
            ))
        );
        assert_eq!(
            sources[0].unpack_display,
            format!(".phprt/build/deps/src/zlib-ng-compat/2.3.3-build_id-{scope}/src")
        );
    }

    #[test]
    fn dep_rebuild_policy_reaches_sources() {
        let root = Path::new("/root");
        let cache = Path::new("/cache");
        let mut fresh = target(
            Kind::Dep,
            "luajit",
            "https://example.com/luajit/archive/v2.1.tar.gz",
        );
        fresh.rebuild = Some("fresh".into());
        let plain = target(
            Kind::Dep,
            "zlib",
            "https://example.com/zlib/archive/v1.3.tar.gz",
        );

        let sources = collect(
            Some(&product()),
            "php",
            &[&fresh, &plain],
            root,
            cache,
            None,
        )
        .unwrap();
        assert!(sources[0].rebuild_fresh);
        assert!(!sources[1].rebuild_fresh);
    }

    #[test]
    fn same_item_same_file_name_still_conflicts() {
        let root = Path::new("/root");
        let cache = Path::new("/cache");
        let a = target(Kind::Dep, "foo", "https://example.com/a/v1.0.tar.gz");
        let b = target(Kind::Dep, "foo", "https://example.com/b/v1.0.tar.gz");

        let err = collect(Some(&product()), "php", &[&a, &b], root, cache, None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("缓存文件名冲突"), "{err}");
    }
}
