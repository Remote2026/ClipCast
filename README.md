# ClipCast

![ClipCast product overview](docs/images/hero.png)

**Copy once. Share across your LAN.**
**一次复制，内网即达。**

ClipCast is a lightweight Windows / macOS desktop utility for sharing clipboard content across a local network. Copy something, confirm the compact prompt, and send a private LAN link. Files never leave your computer, and recipients only need a browser.

## Features

- **Copy → Prompt → Link**: files, folders, screenshots, or text. Nothing is shared until you click Preview or Copy in the prompt.
- **Receiver in browser**: image gallery and lightbox, inline video/audio, PDF preview, folder browsing, ZIP download, and text pages with local long-image export.
- **Personalization**: topbar themes, nickname, signature, avatar; 12 interface languages with RTL support for Arabic.
- **Desktop integration**: tray app, start with system, pause/resume listening, link expiry and revocation.
- **Private by design**: no cloud, no account, no upload — everything stays on your LAN. Optional shared password.

## Screenshots

![ClipCast desktop settings with live receiver preview](docs/images/settings.png)

<p align="center">
  <img src="docs/images/popup.png" width="420" alt="Compact ClipCast quick-share prompt" />
</p>

![ClipCast folder browser and file preview](docs/images/receiver-files.png)

## Install

Run the NSIS installer (no administrator required):

```text
src-tauri\target\release\bundle\nsis\ClipCast_0.1.0_x64-setup.exe
```

Built with Tauri 2, Vue 3, and Rust/Axum.

## Build

On the target OS:

```bash
npm ci && npm run build
cd src-tauri && npx tauri build
```

Both installers can also be cross-compiled from Linux, which is what the
`scripts/cross-compile` helpers do:

```bash
scripts/cross-compile/windows.sh   # x64 exe + NSIS installer (cargo-xwin, needs makensis)
scripts/cross-compile/macos.sh     # universal .app zip (macOS SDK + ld64.lld + rcodesign)
```

The macOS bundle produced this way is ad-hoc signed and not notarized, so the
first launch requires Gatekeeper approval. A signed/notarized `.dmg` must be
built on macOS with an Apple Developer certificate.

## License

Personal use only — you may compile and run it on your own devices, but commercial use and redistribution are not allowed. See [LICENSE](LICENSE).

## 中文简介

轻量的 Windows / macOS 局域网剪贴板共享工具。复制文件、截图或文字后，在右下角提示框点击“预览”或“拷贝”即可生成局域网链接，接收方用浏览器即可查看图片、播放视频、浏览文件夹或导出长图。所有内容仅在内网传输，不经过云端。
