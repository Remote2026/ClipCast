# ClipCast QA

- `app.spec.ts`：Playwright 浏览器功能、语言、视觉与响应式验收。演示数据仅在 `?preview=1` 下启用；不带该参数的 `/share/<id>` 走真实 API，未启动服务时显示“链接不可用”。
- `settings-desktop.png`、`receiver-text.png`、`receiver-mobile.png`、`receiver-files.png`、`receiver-image-lightbox.png`：Vue 3 版最终界面截图，默认英文并显示最新品牌口号。
- `popup-compact.png`：Windows 实机浮窗截图，用于确认右下角位置、紧凑尺寸及无滚动条。
- `taskbar-icon.png`：从 release 可执行文件提取的任务栏图标验收。

真实 MP4 分享页通过浏览器实测：`controls=true`、`playsInline=true`、`readyState=4`、时长 60.04 秒、无媒体错误；`Range: bytes=0-1023` 返回 `206 Partial Content`、`Content-Range: bytes 0-1023/20501373` 和 `video/mp4`。真实大图分享页按单图大尺寸 `contain` 展示，宽度约 774px，灯箱可正常打开且无控制台错误。

运行：

```powershell
npm run build
npx playwright test
```
