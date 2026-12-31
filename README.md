# BupoBar 官方组件

适用于支持目录格式 2 的 BupoBar Windows x64 客户端。在「组件栏 → … → 管理组件」安装并启用。截图、天气、番茄钟和监控可同时使用。旧版客户端只支持声明式目录，需要先更新主程序。

| 组件源码 | 功能 | Windows x64 |
| --- | --- | --- |
| [区域截图](plugins/screenshot/main.rs) | 截取区域、标注、贴图和暂存 | [2.3.0](plugins/screenshot/2.3.0/screenshot.exe) |
| [磁盘](plugins/disk-space/main.rs) | 查看各磁盘的活动率、容量和剩余空间 | [2.1.0](plugins/disk-space/2.1.0/disk-space.exe) |
| [内存](plugins/memory/main.rs) | 查看已用内存和进程占用排名 | [2.1.0](plugins/memory/2.1.0/memory.exe) |
| [处理器](plugins/cpu/main.rs) | CPU 实时趋势、运行时间和进程占用排名 | [2.1.0](plugins/cpu/2.1.0/cpu.exe) |
| [天气](plugins/weather/main.rs) | 城市搜索、实况与七日预报 | [2.3.0](plugins/weather/2.3.0/weather.exe) |
| [番茄钟](plugins/pomodoro/main.rs) | 自定义专注时间、暂停和重置 | [1.0.0](plugins/pomodoro/1.0.0/pomodoro.exe) |

## 程序和权限

- 内存、处理器、磁盘组件可独立固定和启停。客户端传入 `--snapshot` 获取 JSON 格式的本机使用率、进程排名或卷容量。只在本地处理采样数据。左键查看监控，右键管理，按住固定胶囊拖动可调整顺序。单击截图组件打开暂存面板。

- [截图](plugins/screenshot/)按需运行，负责屏幕选区、编辑、贴图、暂存和拖放。关闭组件会清空本次会话的图像。
- 天气由独立进程向 [Open-Meteo](https://open-meteo.com/) 查询城市及预报，地区名或坐标会发送给服务商。数据采用 CC BY 4.0。中文搜索也会向同一服务查询拼音，并合并去重。拼音转换使用 [pinyin](https://crates.io/crates/pinyin)。
- 番茄钟进程按单调时钟倒计时，通过标准输入接收切换和重置指令，关闭面板后继续运行。右键天气、截图或番茄钟可进入对应设置页。
- 客户端从本仓库 main 分支读取 [catalog.json](catalog.json)，按固定路径 `plugins/<id>/<version>/<id>.exe` 下载选定版本，校验大小和 SHA-256 后安装。天气更新与地区搜索需要网络。
- 这些 EXE 以当前用户权限运行，未做沙箱隔离。校验值与程序同源，只能检查文件是否与目录一致。请确认信任本仓库后再启用。

## 开发和发布

使用 Windows x64、Rust MSVC、Windows SDK 和 PowerShell 7。在仓库根目录运行以下命令。

```powershell
cargo test --release --locked
cargo clippy --release --locked --all-targets -- -D warnings
cargo build --release --locked
```

修改组件源码后，递增对应 `plugin.json` 的三段式版本，再运行 `./package.ps1`。脚本沿用已发布版本的文件，仅对新版本复制编译产物。请保留旧版本，核对目录、源代码和安装包后一起提交。
