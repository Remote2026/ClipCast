export function downloadUrlFor(shareId: string, attachmentId: string): string {
  return `/api/share/${encodeURIComponent(shareId)}/download/${encodeURIComponent(attachmentId)}`;
}

export function zipUrl(shareId: string, attachmentId: string): string {
  return `/api/share/${encodeURIComponent(shareId)}/zip/${encodeURIComponent(attachmentId)}`;
}

export function imageUrl(shareId: string, attachmentId: string): string {
  return `/api/share/${encodeURIComponent(shareId)}/image/${encodeURIComponent(attachmentId)}`;
}

export function fileUrlFor(
  shareId: string,
  attachmentId: string,
  path: string,
): string {
  return `/api/share/${encodeURIComponent(shareId)}/download/${encodeURIComponent(attachmentId)}?path=${encodeURIComponent(path)}`;
}

export function browseUrl(shareId: string, attachmentId: string, path: string): string {
  return `/api/share/${encodeURIComponent(shareId)}/browse/${encodeURIComponent(attachmentId)}?path=${encodeURIComponent(path)}`;
}

export function previewUrl(shareId: string, attachmentId: string, path: string): string {
  return `/api/share/${encodeURIComponent(shareId)}/preview/${encodeURIComponent(attachmentId)}?path=${encodeURIComponent(path)}`;
}

export function folderImageUrl(
  shareId: string,
  attachmentId: string,
  path: string,
): string {
  return `/api/share/${encodeURIComponent(shareId)}/image/${encodeURIComponent(attachmentId)}?path=${encodeURIComponent(path)}`;
}

export function mediaUrl(shareId: string, attachmentId: string): string {
  return `/api/share/${encodeURIComponent(shareId)}/media/${encodeURIComponent(attachmentId)}`;
}

export function mediaUrlForPath(
  shareId: string,
  attachmentId: string,
  path: string,
): string {
  return `/api/share/${encodeURIComponent(shareId)}/media/${encodeURIComponent(attachmentId)}?path=${encodeURIComponent(path)}`;
}
