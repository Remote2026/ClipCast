import {
  languageLocales,
  normalizeLanguage,
  t,
  type LanguageCode,
} from "./i18n";

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const index = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const value = bytes / 1024 ** index;
  const precision = index === 0 || value >= 10 ? 0 : 1;
  return `${value.toFixed(precision)} ${units[index]}`;
}

export function formatDateTime(timestamp: number, language: LanguageCode = "en"): string {
  return new Intl.DateTimeFormat(languageLocales[normalizeLanguage(language)], {
    month: "numeric",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  }).format(new Date(timestamp * 1000));
}

export function formatRemaining(timestamp: number, language: LanguageCode = "en"): string {
  const seconds = Math.max(0, timestamp - Math.floor(Date.now() / 1000));
  if (seconds < 3600) {
    return t(language, "receiver.expiresMinutes", {
      count: Math.max(1, Math.ceil(seconds / 60)),
    });
  }
  if (seconds < 86400) {
    return t(language, "receiver.expiresHours", {
      count: Math.ceil(seconds / 3600),
    });
  }
  return t(language, "receiver.expiresDays", {
    count: Math.ceil(seconds / 86400),
  });
}

export function fileKindLabel(kind: string, language: LanguageCode = "en"): string {
  if (kind === "text") return t(language, "receiver.kindText");
  if (kind === "image") return t(language, "receiver.kindImage");
  if (kind === "files") return t(language, "receiver.kindFiles");
  return t(language, "receiver.kindContent");
}

export function looksLikeCode(text: string): boolean {
  return [
    /\bfunction\s+\w+/,
    /\bconst\s+\w+\s*=/,
    /\blet\s+\w+\s*=/,
    /\bdef\s+\w+\(/,
    /\bfn\s+\w+\(/,
    /<\/?[a-z][\s\S]*>/i,
    /[{};]\s*$/m,
    /^\s*#include\s+/m,
    /\b(SELECT|INSERT|UPDATE|DELETE)\s+/i,
  ].some((pattern) => pattern.test(text));
}

export function safeFileName(name: string): string {
  const cleaned = name.trim().replace(/[\\/:*?"<>|]/g, "-") || "clipcast";
  return cleaned.slice(0, 60);
}

/**
 * Resolves the visible title of a share. Generic shares (multi-file, clipboard
 * image, text) carry an empty title and are localized from kind + item count.
 */
export function shareTitle(
  source: { title?: string | null; kind: string; itemCount?: number },
  language: LanguageCode = "en",
): string {
  const title = (source.title ?? "").trim();
  if (title) return title;
  if (source.kind === "text") return t(language, "title.text");
  if (source.kind === "image") return t(language, "title.image");
  if (source.kind === "files") {
    return t(language, "title.files", { count: source.itemCount ?? 0 });
  }
  return t(language, "receiver.kindContent");
}
