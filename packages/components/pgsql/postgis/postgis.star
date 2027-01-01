# PostGIS 3.6 核心扩展，构建到 pgsql 安装树。
#
# 先只启用 core（postgis / topology / tiger geocoder），关闭 raster（GDAL）、
# SFCGAL 和 GUI；address_standardizer 使用已有 pcre2。raster / SFCGAL 后续作为
# 单独 feature 或组件接入。
def target(ctx):
    return component(
        modes = ["standalone"],
        needs = ["geos", "proj", "json-c", "protobuf-c", "libxml2", "pcre2"],
        configure = [
            "--disable-rpath",
            "--prefix={tree}",
            "--with-pgconfig={tree}/bin/pg_config",
            "--with-geosconfig={dep:geos}/bin/geos-config",
            "--with-projdir={dep:proj}",
            "--with-jsondir={dep:json-c}",
            "--with-protobufdir={dep:protobuf-c}",
            "--with-xml2config={dep:libxml2}/bin/xml2-config",
            "ac_cv_path_PROTOCC={dep:protobuf-c}/bin/protoc-c",
            "--with-pcredir={dep:pcre2}",
            "--without-raster",
            "--without-sfcgal",
            "--without-gui",
        ],
        desc = "PostGIS 3.6 核心扩展（暂不启用 raster / SFCGAL）",
    )


TARGET = target
