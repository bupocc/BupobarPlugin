# 区域截图

安装并启用后，从控制中心选择「区域截图」或使用已配置的快捷键。单击选择窗口，拖动框选区域。支持标注、遮挡、贴图、复制、另存 PNG 或 JPEG 和虚拟文件拖放。

[main.rs](main.rs) 运行独立的 Windows 消息循环。客户端通过标准输入逐行发送 `capture`、`panel`、`history on`、`history off` 或 `quit`。收到 EOF 后退出。`ping` 用于检查连接。

[capture.rs](capture.rs) 负责读取屏幕和图片输出，[selection.rs](selection.rs) 处理选区，[editor.rs](editor.rs) 与 [render.rs](render.rs) 处理标注及渲染，[pin.rs](pin.rs) 实现贴图，[screenshot/](screenshot/) 提供面板和拖放。

仅在用户操作时截取屏幕、写剪贴板、保存文件或拖放。暂存保留在进程内存中，最多 8 张且总量不超过 96 MiB。退出、更新或停用组件会关闭编辑器与贴图并释放暂存。

右键「区域截图」打开组件设置，可编辑快捷键、自动暂存、默认保存目录、PNG 或 JPEG 格式及 JPEG 质量。客户端通过标准输入的 `options` 消息传递保存选项。拖放始终使用 PNG。

点击暂存面板右上角的折角可固定面板，再拖动标题移动。贴图保留所选区域的底图及标注历史，点击贴图即可继续编辑，支持撤销和重做。按 Esc 可取消本次编辑，退出编辑后再次按 Esc 关闭选中的贴图。暂存、复制和导出只使用合成后的图像。
