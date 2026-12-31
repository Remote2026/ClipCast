import { invoke } from "@tauri-apps/api/core";
import type {
  AcceptedShare,
  AppSnapshot,
  PendingShare,
  PopupContext,
  SaveConfigInput,
  SharePublic,
} from "../types";

export function isTauriRuntime(): boolean {
  return "__TAURI_INTERNALS__" in window;
}

// Preview/demo mode must be requested explicitly (`?preview=1`); real share links
// opened from localhost/127.0.0.1 are served by the actual share API.
export function isPreviewMode(): boolean {
  return new URLSearchParams(window.location.search).get("preview") === "1";
}

const mockAvatar = "/default-avatar.png";

export const mockSnapshot: AppSnapshot = {
  config: {
    port: 48620,
    bindIp: "192.168.1.24",
    passwordEnabled: false,
    passwordSet: false,
    expiryDays: 3,
    topbarStyle: "mint",
    nickname: "Peter",
    signature: "",
    avatarPath: null,
    autostart: false,
    paused: false,
    language: "en",
  },
  status: {
    running: true,
    bindIp: "192.168.1.24",
    port: 48620,
    url: "http://192.168.1.24:48620",
    lastError: null,
    activeLinks: 2,
  },
  interfaces: [
    { name: "Wi-Fi", ip: "192.168.1.24", isVirtual: false, recommended: true },
    { name: "Ethernet", ip: "192.168.2.18", isVirtual: false, recommended: true },
    { name: "vEthernet (WSL)", ip: "172.24.160.1", isVirtual: true, recommended: false },
    { name: "Tailscale", ip: "100.88.12.4", isVirtual: true, recommended: false },
  ],
  avatarData: mockAvatar,
  shares: [
    {
      id: "demo-text",
      kind: "text",
      title: "shared-notes.md",
      createdAt: Math.floor(Date.now() / 1000) - 900,
      expiresAt: Math.floor(Date.now() / 1000) + 3 * 86400,
      totalSize: 420,
      itemCount: 0,
      url: "http://192.168.1.24:48620/share/demo-text",
    },
    {
      id: "demo-files",
      kind: "files",
      title: "3 files",
      createdAt: Math.floor(Date.now() / 1000) - 2400,
      expiresAt: Math.floor(Date.now() / 1000) + 2 * 86400,
      totalSize: 3_700_000,
      itemCount: 3,
      url: "http://192.168.1.24:48620/share/demo-files",
    },
  ],
};

export const mockPending: PendingShare = {
  token: "preview",
  kind: "files",
  title: "3 files",
  text: null,
  totalSize: 3_700_000,
  items: [
    {
      name: "1.jpg",
      path: "E:\\photos\\1.jpg",
      size: 1_200_000,
      isDir: false,
      isImage: true,
      mime: "image/jpeg",
      inlineData: null,
    },
    {
      name: "2.jpg",
      path: "E:\\photos\\2.jpg",
      size: 1_500_000,
      isDir: false,
      isImage: true,
      mime: "image/jpeg",
      inlineData: null,
    },
    {
      name: "3.jpg",
      path: "E:\\photos\\3.jpg",
      size: 1_000_000,
      isDir: false,
      isImage: true,
      mime: "image/jpeg",
      inlineData: null,
    },
  ],
};

export async function getAppSnapshot(): Promise<AppSnapshot> {
  if (!isTauriRuntime()) return structuredClone(mockSnapshot);
  return invoke<AppSnapshot>("get_app_snapshot");
}

export async function saveConfig(input: SaveConfigInput): Promise<{
  config: AppSnapshot["config"];
  status: AppSnapshot["status"];
  avatarData: string | null;
}> {
  if (!isTauriRuntime()) {
    const { password: _password, ...rest } = input;
    const config: AppSnapshot["config"] = {
      ...mockSnapshot.config,
      ...rest,
      passwordSet: input.passwordEnabled,
    };
    return {
      config,
      status: {
        ...mockSnapshot.status,
        running: !input.paused,
        url: input.paused ? null : `http://${input.bindIp}:${input.port}`,
        bindIp: input.bindIp,
        port: input.port,
      },
      avatarData: mockAvatar,
    };
  }
  return invoke("save_config", { input });
}

export async function chooseAvatar(): Promise<string | null> {
  if (!isTauriRuntime()) {
    await new Promise((resolve) => window.setTimeout(resolve, 450));
    return mockAvatar;
  }
  return invoke<string | null>("choose_avatar");
}

export async function revokeShare(id: string): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke("revoke_share", { id });
}

export async function getPopupContext(): Promise<PopupContext> {
  if (!isTauriRuntime()) {
    return { pending: structuredClone(mockPending), language: "en" };
  }
  return invoke<PopupContext>("get_popup_context");
}

export async function acceptPending(): Promise<AcceptedShare> {
  if (!isTauriRuntime()) {
    await new Promise((resolve) => window.setTimeout(resolve, 420));
    return {
      share: { id: "demo-files", kind: "files", title: "3 files" },
      url: "http://192.168.1.24:48620/share/demo-files",
    };
  }
  return invoke<AcceptedShare>("accept_pending");
}

export async function discardPending(): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke("discard_pending");
}

export async function copyShareLink(url: string): Promise<void> {
  if (!isTauriRuntime()) {
    await navigator.clipboard?.writeText(url).catch(() => undefined);
    return;
  }
  return invoke("copy_share_link", { url });
}

export async function pausePopupTimer(paused: boolean, remainingMs?: number): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke("pause_popup_timer", { paused, remainingMs });
}

export async function setPopupFocusable(focusable: boolean): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke("set_popup_focusable", { focusable });
}

export async function openExternal(url: string): Promise<void> {
  if (!isTauriRuntime()) {
    window.open(url, "_blank", "noopener,noreferrer");
    return;
  }
  return invoke("open_external", { url });
}

const mockTextShare: SharePublic = {
  id: "demo-text",
  kind: "text",
  title: "shared-notes.md",
  createdAt: Math.floor(Date.now() / 1000) - 900,
  expiresAt: Math.floor(Date.now() / 1000) + 3 * 86400,
  text: `// Example: ClipCast receiver snippet
const message = 'Hello from ClipCast';
function receive() {
  console.log(message);
}

Open a shared note to read it and copy it with one click.`,
  attachments: [],
  totalSize: 520,
  senderName: "Peter",
  senderSignature: "",
  senderAvatar: mockAvatar,
  topbarStyle: "mint",
  passwordRequired: false,
  accessGranted: true,
  language: "en",
};

const mockFilesShare: SharePublic = {
  id: "demo-files",
  kind: "files",
  title: "3 files",
  createdAt: Math.floor(Date.now() / 1000) - 1200,
  expiresAt: Math.floor(Date.now() / 1000) + 3 * 86400,
  text: null,
  attachments: [
    { id: "1", name: "1.jpg", path: "", size: 1_200_000, isDir: false, isImage: true, mime: "image/jpeg", inlineData: null },
    { id: "2", name: "2.jpg", path: "", size: 1_500_000, isDir: false, isImage: true, mime: "image/jpeg", inlineData: null },
    { id: "3", name: "3.jpg", path: "", size: 983_000, isDir: false, isImage: true, mime: "image/jpeg", inlineData: null },
    { id: "4", name: "shared-notes.md", path: "", size: 12_000, isDir: false, isImage: false, mime: "text/markdown", inlineData: null },
  ],
  totalSize: 3_695_000,
  senderName: "Peter",
  senderSignature: "",
  senderAvatar: mockAvatar,
  topbarStyle: "mint",
  passwordRequired: false,
  accessGranted: true,
  language: "en",
};

const mockFolderNodes: Record<string, import("../types").BrowserNode[]> = {
  "": [
    { name: "images", relPath: "images", size: 0, isDir: true, previewKind: "directory" },
    { name: "README.md", relPath: "README.md", size: 2480, isDir: false, previewKind: "text" },
    { name: "preview.png", relPath: "preview.png", size: 842_000, isDir: false, previewKind: "image" },
  ],
  images: [
    { name: "1.jpg", relPath: "images/1.jpg", size: 1_200_000, isDir: false, previewKind: "image" },
    { name: "2.jpg", relPath: "images/2.jpg", size: 1_500_000, isDir: false, previewKind: "image" },
  ],
};

export function getMockShare(id: string): SharePublic {
  if (id === "demo-image") {
    return {
      ...mockFilesShare,
      id,
      title: "screenshot.png",
      attachments: [
        {
          id: "single-image",
          name: "screenshot.png",
          path: "",
          size: 1_200_000,
          isDir: false,
          isImage: true,
          mime: "image/png",
          inlineData: null,
        },
      ],
    };
  }
  if (id === "demo-folder") {
    return {
      ...mockFilesShare,
      id,
      kind: "files",
      title: "project-assets",
      attachments: [
        { id: "folder", name: "project-assets", path: "", size: 3_800_000, isDir: true, isImage: false, mime: "inode/directory", inlineData: null },
      ],
    };
  }
  return id === "demo-text" ? structuredClone(mockTextShare) : structuredClone(mockFilesShare);
}

export function getMockBrowserNodes(relPath: string): import("../types").BrowserNode[] {
  return structuredClone(mockFolderNodes[relPath] ?? []);
}

export async function fetchShare(id: string): Promise<SharePublic> {
  const response = await fetch(`/api/share/${encodeURIComponent(id)}`, { credentials: "same-origin" });
  const body = (await response.json()) as SharePublic & { error?: string };
  if (!response.ok) throw new Error(body.error || "Unable to open link");
  return body;
}

export async function authenticateShare(id: string, password: string): Promise<void> {
  const response = await fetch(`/api/share/${encodeURIComponent(id)}/auth`, {
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ password }),
  });
  const body = (await response.json()) as { ok?: boolean; message?: string; error?: string };
  if (!response.ok || !body.ok) throw new Error(body.message || body.error || "Incorrect password");
}
