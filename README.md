# BupoBar 官方插件

适用于支持目录格式 2 的 BupoBar Windows x64 客户端。在「设置 → 插件」安装并启用。截图和中岛指标可以同时使用。旧版客户端只支持声明式目录，需要先更新主程序。

| 插件源码 | 功能 | Windows x64 |
| --- | --- | --- |
| [区域截图](plugins/screenshot/main.rs) | 区域截图、标注、暂存、贴图和拖放 | [2.0.0](plugins/screenshot/2.0.0/screenshot.exe) |
| [年度进度](plugins/year-progress/main.rs) | 查看今年的进度和剩余天数 | [2.0.0](plugins/year-progress/2.0.0/year-progress.exe) |
| [磁盘空间](plugins/disk-space/main.rs) | 显示 C 盘当前可用空间 | [2.0.0](plugins/disk-space/2.0.0/disk-space.exe) |
| [内存占用](plugins/memory/main.rs) | 查看物理内存使用率 | [2.0.0](plugins/memory/2.0.0/memory.exe) |
| [开机时长](plugins/uptime/main.rs) | 自上次系统启动以来的时长 | [2.0.0](plugins/uptime/2.0.0/uptime.exe) |
| [世界时钟](plugins/utc-clock/main.rs) | 对照本地时间查看 UTC 时间 | [2.0.0](plugins/utc-clock/2.0.0/utc-clock.exe) |

## 程序和权限

- [截图](plugins/screenshot/)按需运行，负责屏幕选区、编辑、贴图、暂存和拖放。关闭插件会清空本次会话的图像。
- 指标进程读取 Windows 系统信息，向标准输出写入一行 UTF-8 文本后退出。客户端在中岛空闲时采样，最多显示 64 个字符，超时 3 秒。
- 客户端从本仓库 main 分支读取 [catalog.json](catalog.json)，按固定路径 `plugins/<id>/<version>/<id>.exe` 下载选定版本，校验大小和 SHA-256 后安装。已安装的程序可离线使用。
- 这些 EXE 以当前用户权限运行，未做沙箱隔离。校验值与程序同源，只能检查文件是否与目录一致。请确认信任本仓库后再启用。

## 开发和发布

使用 Windows x64、Rust MSVC、Windows SDK 和 PowerShell 7。在仓库根目录运行以下命令。

```powershell
cargo test --release --locked
cargo clippy --release --locked --all-targets -- -D warnings
cargo build --release --locked
```

修改插件源码后，递增对应 `plugin.json` 的三段式版本，再运行 `./package.ps1`。脚本拒绝覆盖已发布的不同文件。请保留旧版本，检查目录、源代码和安装包后一起提交。仅修改单个插件时请使用相同构建环境，避免无关程序的二进制变化。
