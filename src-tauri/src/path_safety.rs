use std::fs;
use std::path::{Component, Path, PathBuf};

pub fn normalize_rel(rel: &str) -> Result<PathBuf, String> {
    if rel.len() > 4096 || rel.contains('\0') {
        return Err("无效路径".to_string());
    }
    let normalized = rel.replace('\\', "/");
    let mut output = PathBuf::new();
    for component in Path::new(&normalized).components() {
        match component {
            Component::Normal(value) => output.push(value),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err("禁止越界路径".to_string());
            }
        }
    }
    Ok(output)
}

pub fn resolve_in_root(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let root = fs::canonicalize(root).map_err(|_| "共享根目录不存在".to_string())?;
    let relative = normalize_rel(rel)?;
    let candidate = root.join(&relative);
    for part in relative.ancestors() {
        if part.as_os_str().is_empty() {
            continue;
        }
        let current = root.join(part);
        if let Ok(metadata) = fs::symlink_metadata(&current) {
            if metadata.file_type().is_symlink() {
                return Err("不允许访问符号链接".to_string());
            }
        }
    }
    let resolved = fs::canonicalize(&candidate).map_err(|_| "文件不存在".to_string())?;
    if !resolved.starts_with(&root) {
        return Err("禁止越界路径".to_string());
    }
    Ok(resolved)
}

pub fn list_directory(root: &Path, rel: &str) -> Result<Vec<(String, String, u64, bool)>, String> {
    let dir = resolve_in_root(root, rel)?;
    if !dir.is_dir() {
        return Err("目标不是文件夹".to_string());
    }
    let mut items = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|error| format!("无法读取目录：{error}"))? {
        let entry = entry.map_err(|error| format!("无法读取目录项：{error}"))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("无法读取目录项类型：{error}"))?;
        if file_type.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let meta = entry
            .metadata()
            .map_err(|error| format!("无法读取目录项信息：{error}"))?;
        let child_rel = if rel.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", rel.trim_matches('/'), name)
        };
        items.push((name, child_rel, meta.len(), meta.is_dir()));
    }
    items.sort_by(|left, right| {
        right
            .3
            .cmp(&left.3)
            .then_with(|| left.0.to_lowercase().cmp(&right.0.to_lowercase()))
    });
    Ok(items)
}

pub fn is_previewable_image(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|value| value.to_str())
            .map(|value| value.to_ascii_lowercase())
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico")
    )
}

pub fn is_previewable_text(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|value| value.to_str())
            .map(|value| value.to_ascii_lowercase())
            .as_deref(),
        Some(
            "txt"
                | "md"
                | "markdown"
                | "json"
                | "js"
                | "jsx"
                | "ts"
                | "tsx"
                | "css"
                | "scss"
                | "html"
                | "xml"
                | "yaml"
                | "yml"
                | "toml"
                | "rs"
                | "go"
                | "py"
                | "java"
                | "c"
                | "h"
                | "cpp"
                | "hpp"
                | "cs"
                | "sh"
                | "bat"
                | "ps1"
                | "sql"
                | "log"
                | "csv"
        )
    )
}

pub fn preview_kind(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase());
    if is_previewable_image(path) {
        "image"
    } else if is_previewable_text(path) {
        "text"
    } else if matches!(
        extension.as_deref(),
        Some("mp4" | "webm" | "mov" | "m4v" | "ogv" | "mkv")
    ) {
        "video"
    } else if matches!(
        extension.as_deref(),
        Some("mp3" | "wav" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "flac")
    ) {
        "audio"
    } else if extension.as_deref() == Some("pdf") {
        "pdf"
    } else {
        "file"
    }
}

/// Resolves the on-disk file targeted by a download request.
/// Folder attachments resolve `rel` inside the shared folder; file attachments
/// are used directly after rejecting traversal components.
pub fn resolve_download_path(
    is_dir: bool,
    stored_path: &str,
    rel: &str,
) -> Result<PathBuf, String> {
    if stored_path.len() > 4096 || stored_path.contains('\0') {
        return Err("invalid stored path".to_string());
    }
    if is_dir {
        if rel.is_empty() {
            return Err("a file path is required".to_string());
        }
        let resolved = resolve_in_root(Path::new(stored_path), rel)?;
        if !resolved.is_file() {
            return Err("target is not a file".to_string());
        }
        return Ok(resolved);
    }
    let path = Path::new(stored_path);
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("path traversal is not allowed".to_string());
    }
    Ok(path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "clipcast-path-{tag}-{}",
            crate::security::random_token(6)
        ));
        fs::create_dir_all(&dir).unwrap();
        fs::canonicalize(&dir).unwrap()
    }

    #[test]
    fn normalize_rel_accepts_plain_and_current_dir_components() {
        assert_eq!(
            normalize_rel("a/b.txt").unwrap(),
            PathBuf::from("a").join("b.txt")
        );
        assert_eq!(
            normalize_rel("a/./b.txt").unwrap(),
            PathBuf::from("a").join("b.txt")
        );
        assert_eq!(
            normalize_rel("a\\b.txt").unwrap(),
            PathBuf::from("a").join("b.txt")
        );
        assert_eq!(normalize_rel("").unwrap(), PathBuf::new());
    }

    #[test]
    fn normalize_rel_rejects_traversal_absolute_and_nul() {
        assert!(normalize_rel("../secret").is_err());
        assert!(normalize_rel("a/../../secret").is_err());
        assert!(normalize_rel("/etc/passwd").is_err());
        #[cfg(windows)]
        assert!(normalize_rel("C:\\Windows\\win.ini").is_err());
        assert!(normalize_rel("a\0b").is_err());
        assert!(normalize_rel(&"a".repeat(4097)).is_err());
    }

    #[test]
    fn resolve_in_root_returns_canonical_path_for_nested_file() {
        let root = temp_dir("nested");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("sub").join("file.txt"), b"ok").unwrap();
        let resolved = resolve_in_root(&root, "sub/file.txt").unwrap();
        assert_eq!(resolved, root.join("sub").join("file.txt"));
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn resolve_in_root_rejects_escape_attempts() {
        let root = temp_dir("escape");
        fs::write(root.join("inside.txt"), b"ok").unwrap();
        assert!(resolve_in_root(&root, "../outside.txt").is_err());
        assert!(resolve_in_root(&root, "missing.txt").is_err());
        fs::remove_dir_all(&root).ok();
    }

    #[cfg(unix)]
    #[test]
    fn resolve_in_root_rejects_symlink_escape() {
        use std::os::unix::fs::symlink;
        let root = temp_dir("symlink-root");
        let outside = temp_dir("symlink-outside");
        fs::write(outside.join("secret.txt"), b"secret").unwrap();
        symlink(&outside, root.join("link")).unwrap();
        assert!(resolve_in_root(&root, "link/secret.txt").is_err());
        fs::remove_dir_all(&root).ok();
        fs::remove_dir_all(&outside).ok();
    }

    #[test]
    fn resolve_download_path_resolves_files_inside_shared_folder() {
        let root = temp_dir("download");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("sub").join("doc.pdf"), b"pdf").unwrap();
        let root_str = root.to_string_lossy().to_string();
        let resolved = resolve_download_path(true, &root_str, "sub/doc.pdf").unwrap();
        assert_eq!(resolved, root.join("sub").join("doc.pdf"));
        assert!(resolve_download_path(true, &root_str, "").is_err());
        assert!(resolve_download_path(true, &root_str, "../x").is_err());
        assert!(resolve_download_path(true, &root_str, "sub").is_err());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn resolve_download_path_keeps_plain_file_paths_and_rejects_traversal() {
        let direct = PathBuf::from("C:\\Users\\demo\\note.txt");
        assert_eq!(
            resolve_download_path(false, direct.to_string_lossy().as_ref(), "").unwrap(),
            direct
        );
        assert!(resolve_download_path(false, "C:\\Users\\..\\secret.txt", "").is_err());
        assert!(resolve_download_path(false, &"a".repeat(4097), "").is_err());
    }
}
