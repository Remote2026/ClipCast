export type MediaKind = "video" | "audio" | "pdf" | "image" | "text" | "file";

export function mediaKind(name: string, mime = ""): MediaKind {
  const lowerMime = mime.toLowerCase();
  const extension = name.toLowerCase().split(".").pop() ?? "";
  if (lowerMime.startsWith("video/") || ["mp4", "webm", "mov", "m4v", "ogv", "mkv"].includes(extension)) {
    return "video";
  }
  if (
    lowerMime.startsWith("audio/") ||
    ["mp3", "wav", "m4a", "aac", "ogg", "oga", "opus", "flac"].includes(extension)
  ) {
    return "audio";
  }
  if (lowerMime === "application/pdf" || extension === "pdf") return "pdf";
  if (lowerMime.startsWith("image/") || ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico"].includes(extension)) {
    return "image";
  }
  if (
    lowerMime.startsWith("text/") ||
    ["txt", "md", "json", "js", "ts", "css", "html", "xml", "yaml", "yml", "toml", "rs", "py", "sql", "csv"].includes(extension)
  ) {
    return "text";
  }
  return "file";
}

export function mockImageData(name: string): string {
  const palette = [
    ["#f8e8d8", "#e98445", "#0f8b7c"],
    ["#e8f5f2", "#0f8b7c", "#e98445"],
    ["#eff4f3", "#1b776b", "#f0a16d"],
  ];
  const [bg, accent, secondary] = palette[name.length % palette.length];
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="640" height="480" viewBox="0 0 640 480"><rect width="640" height="480" fill="${bg}"/><circle cx="460" cy="160" r="92" fill="${accent}"/><path d="M0 360 L280 480 L0 480 Z" fill="${secondary}"/><rect x="78" y="72" width="112" height="112" fill="${accent}" opacity=".92"/></svg>`;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}
