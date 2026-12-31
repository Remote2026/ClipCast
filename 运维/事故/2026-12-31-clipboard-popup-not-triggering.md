# 2026-12-31 复制文件无法触发右下角弹窗

级别：三级  
状态：已恢复  
处理人：Codex

## 影响

Windows 本机复制文件后，ClipCast 右下角确认浮窗没有弹出；接收端与已有分享链接不受影响。问题局限于剪贴板文件监听触发链路。

## 时间线

| 时间（北京时间） | 发生了什么 / 做了什么 | 谁 |
| --- | --- | --- |
| 19:47 | 用户反馈 `Ctrl+C` 复制文件后右下角不弹窗，并询问是否有日志 | peter wu |
| 19:49 | 排查发现无本地运行日志；剪贴板文件读取失败被 `unwrap_or_default()` 吞掉；同文件非文本指纹永久去重 | Codex |
| 19:50 | 新增加日志模块、文件读取三次重试、400ms 同内容防抖窗口，并补充单元测试 | Codex |
| 19:57 | 重建 release，首次实测同一文件在 3.6 秒后再次复制可重新触发 | Codex |
| 20:05 | 最终安装包重建并复验：浮窗可见，日志完整，33 项 Rust 测试通过 | Codex |

## 原因

直接原因：

1. `last_snapshot` 对文件/图片做永久指纹去重，同一文件在弹窗消失或手动关闭后再次复制不会触发。
2. Windows 剪贴板被其他监听软件短暂占用时，`get_files()` 失败且被静默转成空列表。
3. 应用没有持久化运行日志，无法区分暂停、隐私标记、读锁、重复去重和浮窗显示失败。

根因：剪贴板触发链路缺少可观测性与临时失败恢复，去重状态没有时间边界。

## 怎么处理的

- 新增 `%APPDATA%\com.peterwu.clipcast\clipcast.log`，1 MiB 自动轮转为 `clipcast.log.1`。
- 记录启动配置、剪贴板事件、忽略原因、读锁重试、HTTP 服务启动/停止、浮窗显示、过期、用户关闭与链接创建。
- 文件列表读取失败时重试 3 次，每次间隔 40ms，并记录每次失败与恢复。
- 非文本同内容指纹只在 400ms 内防抖，超过窗口后再次复制同一文件会重新弹窗。
- 不在日志中记录剪贴板文本内容或密码。

## 验证

- 最终 release 启动后，`clipcast.log` 记录启动配置、剪贴板监听和 HTTP 服务监听。
- 对当前剪贴板中的同一个 MP4 文件连续触发两次，中间间隔 3.6 秒：
  - `20:05:31.734 pending_created kind=files ...`
  - `20:05:31.734 clipboard_event kind=files reason=file-copy`
  - `20:05:31.734 popup shown ... position=1550,849 size=356x169`
  - `20:05:35.349 pending_created kind=files ...`
  - `20:05:35.353 popup shown ... position=1550,849 size=356x169`
- Win32 窗口探测确认 `ClipCast Quick Share|1550,849,356x169` 可见，位于 Windows 工作区右下角。
- 单次复制产生的重复 watcher 回调被 `duplicate-within-window kind=files window_ms=400` 正确抑制。
- `cargo test --offline`：33 项通过，0 项失败。
- `npx tauri build --bundles nsis`：通过，安装包 2.61 MiB。

## 遗留的事

- 本机仍存在旧进程 `lanclip.exe`（PID 11288）；新版本通过重试降低冲突影响，但旧进程仍可能争用剪贴板。
- macOS 剪贴板路径需在 macOS 构建机复验。
