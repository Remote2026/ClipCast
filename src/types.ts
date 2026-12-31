import type { LanguageCode } from "./lib/i18n";

export type TopbarStyle = "mint" | "midnight" | "sunset" | "graphite";

export interface AppConfig {
  port: number;
  bindIp: string;
  passwordEnabled: boolean;
  passwordSet: boolean;
  expiryDays: number;
  topbarStyle: TopbarStyle;
  nickname: string;
  signature: string;
  avatarPath: string | null;
  autostart: boolean;
  paused: boolean;
  language: LanguageCode;
}

export interface NetworkInterface {
  name: string;
  ip: string;
  isVirtual: boolean;
  recommended: boolean;
}

export interface RuntimeStatus {
  running: boolean;
  bindIp: string;
  port: number;
  url: string | null;
  lastError: string | null;
  activeLinks: number;
}

export interface ShareSummary {
  id: string;
  kind: "text" | "files" | "image" | string;
  title: string;
  createdAt: number;
  expiresAt: number;
  totalSize: number;
  itemCount: number;
  url: string;
}

export interface AppSnapshot {
  config: AppConfig;
  shares: ShareSummary[];
  status: RuntimeStatus;
  interfaces: NetworkInterface[];
  avatarData: string | null;
}

export interface SaveConfigInput {
  port: number;
  bindIp: string;
  passwordEnabled: boolean;
  password?: string;
  expiryDays: number;
  topbarStyle: TopbarStyle;
  nickname: string;
  signature: string;
  autostart: boolean;
  paused: boolean;
  language: LanguageCode;
}

export interface Attachment {
  id: string;
  name: string;
  path: string;
  size: number;
  isDir: boolean;
  isImage: boolean;
  mime: string;
  inlineData: string | null;
}

export interface SharePublic {
  id: string;
  kind: "text" | "files" | "image" | string;
  title: string;
  createdAt: number;
  expiresAt: number;
  text: string | null;
  attachments: Attachment[];
  totalSize: number;
  senderName: string;
  senderSignature: string;
  senderAvatar: string | null;
  topbarStyle: TopbarStyle;
  passwordRequired: boolean;
  accessGranted: boolean;
  language: LanguageCode;
}

export interface BrowserNode {
  name: string;
  relPath: string;
  size: number;
  isDir: boolean;
  previewKind: "directory" | "image" | "text" | "video" | "audio" | "pdf" | "file";
}

export interface PendingItem {
  name: string;
  path: string;
  size: number;
  isDir: boolean;
  isImage: boolean;
  mime: string;
  inlineData: string | null;
}

export interface PendingShare {
  token: string;
  kind: "text" | "image" | "files";
  title: string;
  text: string | null;
  items: PendingItem[];
  totalSize: number;
}

export interface AcceptedShare {
  share: {
    id: string;
    kind: string;
    title: string;
  };
  url: string;
}

export interface PopupContext {
  pending: PendingShare | null;
  language: LanguageCode;
}
