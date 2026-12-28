# 字段路径参考

geoip2 模块的字段路径来自 `.mmdb` 数据库本身，不同来源（MaxMind GeoLite2、
DB-IP 等）路径可能不一样。不要猜，用 `mmdblookup` 查：

```bash
mmdblookup --file /var/lib/GeoIP/GeoLite2-Country.mmdb --ip 8.8.8.8
mmdblookup --file GeoLite2-Country.mmdb --ip 8.8.8.8 country iso_code
mmdblookup --file GeoLite2-City.mmdb    --ip 8.8.8.8 city names en
```

## MaxMind GeoLite2 常用路径

| 数据库 | 路径 | nginx 变量写法（示例） |
| --- | --- | --- |
| Country | `country iso_code` | `$geoip2_data_country_code default=XX country iso_code;` |
| Country | `country names en` | `$geoip2_data_country_name country names en;` |
| Country | `country names zh` | `$geoip2_data_country_name_zh country names zh;` |
| Country | `country names de` | 德语名，按需 |
| City | `city names en` | `$geoip2_data_city_name default=London city names en;` |
| City | `location latitude` | `$geoip2_data_city_lat location latitude;` |
| City | `location longitude` | `$geoip2_data_city_lng location longitude;` |
| City | `postal code` | `$geoip2_data_city_postal postal code;` |
| ASN | `autonomous_system_number` | `$geoip2_data_asn autonomous_system_number;` |
| ASN | `autonomous_system_organization` | `$geoip2_data_asn_org autonomous_system_organization;` |

## 变量语法

```
$变量名 [default=<值>] [source=$变量] <路径...>
```

- `default=<值>`：查不到时的值，省略则变量为空。
- `source=$变量`：用哪个 IP 查询，省略则用 `$remote_addr`。
- `<路径...>`：mmdb 里的字段路径，`mmdblookup` 查到的路径照抄。

## 元数据

```
$变量名 metadata build_epoch;    # 库的构建时间
$变量名 metadata last_check;     # auto_reload 检查时间
$变量名 metadata last_change;    # 最近一次重载时间
```
