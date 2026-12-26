2026-12-25 19:00 openEuler / AlmaLinux / RHEL UBI 构建实例

全新实例，包源镜像按发行版分键（openeuler=TUNA，almalinux=阿里云，UBI 不换），
phprt 用 AlmaLinux 8 编译（GLIBC_2.28；宿主 Fedora 43 编的要 2.39，openEuler 24.03 / EL9 跑不起来）。

- oe2403：nginx gcc 12.3.1 / clang 17.0.6 / php@8.5 全部 PASS
- alma10：nginx gcc 14.4.1 / clang 22.1.8 / php@8.5 全部 PASS
- alma9：gcc 11.5.0 / php@8.5 PASS；clang 首轮 FAIL：
  clang → clang-libs → gcc-toolset-15-gcc-c++ → gcc-toolset-15-runtime，
  /opt/rh/gcc-toolset-15/root/var/spool/mail 属组 mail（gid 12）无映射，
  rpm 4.16 lib/fsm.c:740 fsmChown 失败。加 [families.el] drop_groups = ["mail"] 后
  全新实例 PASS（109s，clang 22.1.8），日志有 "group mail does not exist - using root"
  （lib/rpmfi.c:804）和 postinst semanage 的 SELinux ValueError（包已装上）。
- ubi10：gcc 1024s / clang 3708s PASS（红帽 CDN 慢）；之后放弃 UBI，见补充。

补充（同日）：
- 放弃 UBI（红帽 CDN 国内 10–30 kB/s，没有国内镜像；华为云 /ubi/ 返回的是门户首页），删掉 UBI 用例和 support_oci.ubi10。
- 新二进制（带 drop_groups）全新实例重跑 alma10 / alma9 共 6 个用例全部 PASS。
- 回归（RES=git archive HEAD 快照 + 本次 images.toml，避开工作区里别人未完成的 recipe）：
  oe2403 / debian13 / ubuntu2404 / fedora43 nginx gcc 全部 PASS，mail_group=1（未命中 [families.el]）；
  alma9-clang 快照重跑 PASS，mail_group=0。
