# ClipCast

![ClipCast product overview](docs/images/hero.png)

**Copy once, Share across your LAN**  
**一次复制，内网即达。**

ClipCast is a lightweight Windows and macOS desktop utility for sharing clipboard content across a local network. Copy a file, folder, screenshot, or short piece of text, confirm the compact prompt, and send a private LAN link. Files never pass through a cloud service, and recipients only need a browser.

## Why ClipCast

Most clipboard tools stop at the same computer. Chat apps upload files to a remote service, compress images, expire links unexpectedly, or make recipients install another client. ClipCast stays on your LAN: it detects what you copied, waits for an explicit confirmation, and serves the receiver page directly from your computer.

The result is a small, fast workflow for desks, meeting rooms, labs, studios, and home networks:

1. **Copy** a file, folder, or screenshot. For plain text, copy twice within 600 ms.
2. **Click Preview or Copy** in the compact prompt. No link is created until you click.
3. **Share the link** with a colleague. The browser page is ready immediately.

## Core Features

### Fast, Low-Friction Capture

- Single-copy detection for files, folders, multiple files, and bitmap screenshots.
- Double-copy detection for plain text, using repeated clipboard writes instead of a global keyboard hook or accessibility permission.
- Compact prompt without stealing focus: Windows lower-right above the taskbar, macOS upper-right near the menu bar.
- Three-second dismissal with hover pause. Closing or ignoring the prompt creates no link and publishes nothing.
- Detects its own generated link and ignores password-manager privacy markers so copied credentials are not shared accidentally.

### Receiver Pages That Fit The Content

- Personalized topbar with sender name, signature, topbar theme, and avatar.
- Adaptive image gallery: a single image is shown large with `contain`, while multiple images use a responsive grid.
- Built-in image lightbox with fit and 100% views, previous/next navigation, keyboard controls, and an open-original link.
- Inline video and audio playback plus PDF preview. File streaming supports HTTP Range requests (`206 Partial Content`, `Accept-Ranges`, `Content-Range`).
- Folder browser with common file previews and both single-file and streaming ZIP downloads. Archives are generated on demand without creating a large temporary file.
- Text receiver page with readable formatting and one-click copy.

### Personalization And Languages

<img src="docs/images/default-avatar.png" width="84" align="right" alt="ClipCast default bird avatar" />

- Built-in topbar themes, nickname, personal signature, and custom avatar upload with automatic local compression.
- Cute teal bird default avatar, designed to stay clear at small circular sizes.
- Twelve complete interface languages: English, 简体中文, 繁體中文, 日本語, 한국어, Español, Français, Deutsch, Português, Русский, Bahasa Indonesia, and العربية.
- English is the default. Arabic enables right-to-left layout.
- The settings window, compact prompt, tray menu, and receiver pages all follow the selected language.
- Recipient pages do not show a separate language selector.
- The settings header shows the localized slogan `Copy once, Share across your LAN`. When no custom signature is configured, ClipCast shows the localized default signature automatically (English: `Thought you might find this useful.`).

### Desktop Integration And Control

- System tray application with a high-contrast multi-resolution Windows `.ico` and macOS `.icns` icon.
- Start with system is enabled by default. A user's explicit off choice is preserved.
- LAN interface selection filters common virtual adapters such as VPN, Docker, and WSL while still allowing manual selection.
- Clear port-conflict reporting, automatic retry after a failed bind, and a pause/resume listening switch.
- Persistent active-link management with expiry dates, manual revocation, restart recovery, and periodic expired-link cleanup.

### Local Privacy And Safety

- No account, cloud relay, or third-party upload. The receiver connects directly to the sender's computer.
- Optional shared password with a constant-time hash check, failed-attempt throttling, and an HttpOnly session cookie.
- File shares store path mappings instead of duplicating large files. Directory browsing, previews, downloads, and ZIP creation reject traversal and symlink escapes.
- Bounded folder traversal and archive generation help prevent oversized directories from stalling the app.
- Application state is stored in `%APPDATA%\com.peterwu.clipcast\state.json` on Windows (the platform app-data directory on macOS).

## Screenshots

### Desktop Settings And Live Preview

![ClipCast desktop settings with live receiver preview](docs/images/settings.png)

### Compact Quick-Share Prompt

<p align="center">
  <img src="docs/images/popup.png" width="420" alt="Compact ClipCast quick-share prompt" />
</p>

### Text Receiver

![ClipCast text receiver](docs/images/receiver-text.png)

### Folder Browsing And Preview

![ClipCast folder browser and file preview](docs/images/receiver-files.png)

### Large Image Lightbox

![ClipCast image lightbox](docs/images/receiver-image-lightbox.png)

## Quick Start

### Install On Windows

Run the generated NSIS installer:

```text
src-tauri\target\release\bundle\nsis\ClipCast_0.1.0_x64-setup.exe
```

The installer is generated for the current user and does not require an administrator account.

### Run From Source

Requirements: Node.js 20+, Rust, and the Tauri v2 prerequisites for your operating system.

```powershell
npm install
npm run build
npx tauri build --bundles nsis
```

For development:

```powershell
npx tauri dev
```

The production executable is written to `src-tauri\target\release\clipcast.exe`. The current Windows build is about 9.4 MiB, with an NSIS installer of about 2.6 MiB.

### Verify

```powershell
npm run build
npx playwright test

cd src-tauri
cargo test
cargo check
```

Playwright uses built-in preview data only when `?preview=1` is present. Normal receiver links request the real local API. The test suite covers settings, all major language switch states, the text receiver, image layout and lightbox behavior, folder browsing, and mobile overflow.

## Architecture

- **Desktop shell:** Tauri v2 with Rust and the system WebView
- **Frontend:** Vue 3 `<script setup lang="ts">`, Vite, and `lucide-vue-next`
- **Local HTTP service:** Rust with Axum, streaming file responses, Range support, and on-demand ZIP generation
- **Storage:** local JSON state plus compressed avatar and clipboard bitmap files

macOS follows the same Tauri code paths, but a macOS installer must be built and signed on a macOS machine.

## 中文简介

ClipCast 是一款轻量的 Windows / macOS 局域网剪贴板共享工具。复制文件、文件夹、截图或连续两次复制文字后，在右下角紧凑提示框中点击“预览”或“拷贝”，即可生成局域网分享链接。接收方无需安装客户端，用浏览器即可查看图片、播放视频、浏览文件夹、复制文字。

默认开启开机自启，内置 12 种界面语言且默认英语；设置窗口顶部显示多语言口号“Copy once, Share across your LAN”，未填写个人签名时会自动显示当前语言的默认签名（中文“觉得这个你可能用得上。”，英文“Thought you might find this useful.”）。所有内容仅在本机局域网内传输，不经过云端。
