# BupoBar 官方组件

适用于支持目录格式 2 的 BupoBar Windows x64 客户端。在「组件栏 → … → 管理组件」安装并启用。截图、天气、剪贴板、播放器、番茄钟和监控可同时使用。旧版客户端只支持声明式目录，需要先更新主程序。

| 组件源码 | 功能 | Windows x64 |
| --- | --- | --- |
| [区域截图](plugins/screenshot/main.rs) | 标注、贴图、长截图、录制和 OCR | [2.5.0](plugins/screenshot/2.5.0/screenshot.exe) |
| [磁盘](plugins/disk-space/main.rs) | 查看各磁盘的活动率、容量和剩余空间 | [2.1.0](plugins/disk-space/2.1.0/disk-space.exe) |
| [内存](plugins/memory/main.rs) | 查看已用内存和进程占用排名 | [2.1.0](plugins/memory/2.1.0/memory.exe) |
| [处理器](plugins/cpu/main.rs) | CPU 实时趋势、运行时间和进程占用排名 | [2.1.0](plugins/cpu/2.1.0/cpu.exe) |
| [天气](plugins/weather/main.rs) | 城市搜索、实况与七日预报 | [2.3.0](plugins/weather/2.3.0/weather.exe) |
| [番茄钟](plugins/pomodoro/main.rs) | 5 分钟短休、15 分钟长休和自定义专注 | [1.1.0](plugins/pomodoro/1.1.0/pomodoro.exe) |
| [剪贴板](plugins/clipboard/main.rs) | 搜索、分类和分组收藏 | [1.1.0](plugins/clipboard/1.1.0/clipboard.exe) |
| [播放器](plugins/player/main.rs) | 控制当前 Windows 媒体会话 | [1.0.0](plugins/player/1.0.0/player.exe) |

## 程序和权限

- 内存、处理器、磁盘组件可独立固定和启停。客户端传入 `--snapshot` 获取 JSON 格式的本机使用率、进程排名或卷容量。只在本地处理采样数据。左键查看监控，右键管理，按住固定胶囊拖动可调整顺序。单击截图组件直接框选。

- [截图](plugins/screenshot/)按需运行，负责屏幕选区、编辑、贴图和复制。保存和贴图也会将成图放入系统剪贴板。选区工具栏支持长截图、GIF、无声 MP4 和 Windows 本地 OCR。长截图请框选滚动内容，缓慢向下滚动。F8 结束，Esc 取消。GIF 最长 30 秒，视频最长 10 分钟。录制与长截图采集实时桌面，选区内的标注不会应用到实时画面。翻译前会先展示识别结果，经确认后通过浏览器将文字发送至 Google 翻译。
- 剪贴板组件打开时读取 Windows 历史，固定面板时跟随系统剪贴板刷新。关闭面板后释放预览。收藏中拖动记录到另一条记录上可合组，输入组名并回车，点击组名可以改名。仅在组件进程内保留组名和收藏的系统条目标识，退出后清除。清空历史需要再次确认，会调用 Windows 清空历史。未启用历史时只显示当前可读取的内容。系统可能按用户设置同步剪贴板。
- 播放器进程按来源标识向系统媒体会话发送播放、暂停和切歌指令。新版主程序负责展示封面、时间轴和歌词。在线歌词遵循用户的歌词设置。
- 天气由独立进程向 [Open-Meteo](https://open-meteo.com/) 查询城市及预报，地区名或坐标会发送给服务商。数据采用 CC BY 4.0。中文搜索也会向同一服务查询拼音，并合并去重。拼音转换使用 [pinyin](https://crates.io/crates/pinyin)。
- 番茄钟进程按单调时钟倒计时，通过标准输入接收切换和重置指令，关闭面板后继续运行。新版主程序右键番茄钟即可分别调整三个时长。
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
