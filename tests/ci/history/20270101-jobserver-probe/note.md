# jobserver 形式实测（2027-01-01）

`test.sh` + `harness.py`：16 个各 `sleep 0.5` 的独立任务，池里 3 个令牌（加子进程自带 1 个隐式令牌，上限 4）。
限住时 peak=4、约 2 s；没限住 peak=16、约 0.5 s。make 4.3 从源码编（`--prefix=/tmp/opencode/js/make43`）。
宿主 make 4.4.1、ninja 1.13.1。

| 池 | 程序 | 直接跑 | make 里再调 ninja（`Makefile.sub`） |
| --- | --- | --- | --- |
| fifo | make 4.4 | peak 4 | peak 4（make 把 fifo 传给 ninja） |
| pipe | make 4.4 | peak 4 | peak 16（ninja 警告 Pipe-based protocol is not supported） |
| fifo | make 4.3 | rc=2：`internal error: invalid --jobserver-auth string 'fifo:…'` | 同左 |
| pipe | make 4.3 | peak 4 | peak 16 |
| fifo | ninja 1.13 | peak 4（`Jobserver mode detected`） | — |
| pipe | ninja 1.13 | peak 16（警告后忽略） | — |

两种形式一起写（对照，单独跑过）：`… --jobserver-auth=R,W --jobserver-auth=fifo:P`（fifo 在后）时 make 4.4、ninja
都限住，make 4.3 rc=2；pipe 在后时 make 4.3 / 4.4 限住，ninja 忽略（peak 16）。没有一种写法三者都满足。
