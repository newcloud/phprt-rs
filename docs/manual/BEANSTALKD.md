# Beanstalkd 手册

这篇只写 Beanstalkd 工作队列服务的安装、启动和验证。通用的下载、离线、代理、
全局安装、输出和 `scheme` 参数见 [USER.md](USER.md)，不在这里重复。

## 1. 安装

```bash
phprt install beanstalkd@1.13
.phprt/beanstalkd-1.13/bin/beanstalkd -v
```

当前只有 1.13 线，安装树是 `.phprt/beanstalkd-1.13/`。只安装一个二进制
`bin/beanstalkd`，不生成项目入口。运行时只依赖 libc。

## 2. 构建说明

- 上游只有 Makefile，不需要 configure，也没引入额外依赖。
- 固定 `USE_SYSTEMD=no`，不启用 systemd socket 激活，也不探测宿主 libsystemd。
- 1.13 的 Makefile 无条件带 `-Wall -Werror`；GCC 15 下有两处上游告警会让编译失败
  （`tube.c` 的 `strncpy` 截断、`main.c` 的旧式信号处理函数声明）。recipe 在调用
  make 时通过 `CC` 追加 `-Wno-error=incompatible-pointer-types` 和
  `-Wno-error=stringop-truncation`，只把这两类告警降回警告，没有关闭全部警告。

## 3. 启动

`-b` 指定的 binlog 目录需要事先存在：

```bash
mkdir -p var/beanstalkd
.phprt/beanstalkd-1.13/bin/beanstalkd \
  -l 127.0.0.1 -p 11300 -b var/beanstalkd
```

不用持久化时去掉 `-b` 和目录。修改端口、地址、fsync 间隔等见 `beanstalkd` 的
上游文档（`doc/beanstalkd.ronn`）。phprt 不安装配置文件和 systemd 单元。

## 4. 验证

没有自带客户端，可以用任意 Beanstalkd 客户端或直接发协议命令：

```bash
python3 - <<'PY'
import socket
s = socket.create_connection(("127.0.0.1", 11300), timeout=2)
f = s.makefile("rwb", buffering=0)
f.write(b"put 0 0 10 5\r\nhello\r\n")
print(f.readline().decode().strip())   # INSERTED <id>
f.write(b"reserve-with-timeout 1\r\n")
print(f.readline().decode().strip())   # RESERVED <id> 5
print(f.read(7))                       # b'hello\r\n'
f.write(b"delete 1\r\n")
print(f.readline().decode().strip())   # DELETED
f.write(b"quit\r\n")
s.close()
PY
```

示例里的 `delete 1` 假设 `put` 返回的 id 是 1；不是 1 时换成实际返回的 id。
