use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::models::{AppConfig, ShareRecord, StoredState};

pub const SUPPORTED_LANGUAGES: [&str; 12] = [
    "en", "zh-CN", "zh-TW", "ja", "ko", "es", "fr", "de", "pt", "ru", "id", "ar",
];
pub const TOPBAR_STYLES: [&str; 4] = ["mint", "midnight", "sunset", "graphite"];

const MAX_AVATAR_INPUT_BYTES: usize = 8 * 1024 * 1024;
const MAX_AVATAR_DIMENSION: u32 = 10_000;
const MAX_AVATAR_ALLOC_BYTES: u64 = 256 * 1024 * 1024;

pub fn app_data_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("无法定位数据目录：{error}"))?;
    fs::create_dir_all(&dir).map_err(|error| format!("无法创建数据目录：{error}"))?;
    Ok(dir)
}

fn default_state() -> StoredState {
    StoredState {
        config: AppConfig::default(),
        shares: Vec::new(),
    }
}

pub fn load_state(app: &tauri::AppHandle) -> StoredState {
    migrate_legacy_state(app);
    let Some(dir) = app_data_dir(app).ok() else {
        return default_state();
    };
    let path = dir.join("state.json");
    let Ok(raw) = fs::read_to_string(&path) else {
        return default_state();
    };
    match serde_json::from_str::<StoredState>(&raw) {
        Ok(state) => sanitize_state(state),
        Err(_) => {
            backup_corrupt_state(&dir, &path);
            default_state()
        }
    }
}

fn backup_corrupt_state(dir: &Path, path: &Path) {
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let _ = fs::copy(path, dir.join(format!("state.json.corrupt-{stamp}")));
}

/// Clamps out-of-range config values and drops malformed share records instead of
/// discarding the whole state file.
pub fn sanitize_state(state: StoredState) -> StoredState {
    let mut state = state;
    let defaults = AppConfig::default();
    if state.config.port < 1024 {
        state.config.port = defaults.port;
    }
    if !(1..=365).contains(&state.config.expiry_days) {
        state.config.expiry_days = defaults.expiry_days;
    }
    if !SUPPORTED_LANGUAGES.contains(&state.config.language.as_str()) {
        state.config.language = "en".to_string();
    }
    if !TOPBAR_STYLES.contains(&state.config.topbar_style.as_str()) {
        state.config.topbar_style = "mint".to_string();
    }
    if state.config.bind_ip.parse::<std::net::IpAddr>().is_err() {
        state.config.bind_ip = "0.0.0.0".to_string();
    }
    state.config.nickname = state.config.nickname.trim().chars().take(48).collect();
    if state.config.nickname.is_empty() {
        state.config.nickname = defaults.nickname;
    }
    state.config.signature = state.config.signature.trim().chars().take(120).collect();
    if is_legacy_default_signature(&state.config.signature) {
        state.config.signature.clear();
    }
    for share in &mut state.shares {
        if is_legacy_default_signature(&share.sender_signature) {
            share.sender_signature.clear();
        }
    }
    state
        .shares
        .retain(|share| !share.id.trim().is_empty() && share.id.len() <= 128);
    if state.shares.len() > 5000 {
        state.shares.truncate(5000);
    }
    state
}

fn is_legacy_default_signature(value: &str) -> bool {
    matches!(
        value.trim(),
        "文件与灵感，马上抵达。" | "Files and ideas, delivered instantly."
    )
}

fn migrate_legacy_state(app: &tauri::AppHandle) {
    let Ok(dir) = app_data_dir(app) else {
        return;
    };
    let target = dir.join("state.json");
    if target.exists() {
        return;
    }
    let Some(parent) = dir.parent() else {
        return;
    };
    let legacy = parent.join("com.peterwu.lanclip");
    let legacy_state = legacy.join("state.json");
    if legacy_state.exists() {
        let _ = fs::copy(&legacy_state, &target);
    }
    let legacy_avatar = legacy.join("avatar.png");
    let target_avatar = dir.join("avatar.png");
    if legacy_avatar.exists() && !target_avatar.exists() {
        let _ = fs::copy(&legacy_avatar, &target_avatar);
    }
}

/// Borrowed view of the persisted state so callers can serialize directly
/// under lock instead of cloning the whole share list.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredStateRef<'a> {
    pub config: &'a AppConfig,
    pub shares: &'a [ShareRecord],
}

pub fn write_state_bytes(app: &tauri::AppHandle, data: &[u8]) -> Result<(), String> {
    let dir = app_data_dir(app)?;
    fs::create_dir_all(&dir).map_err(|error| format!("无法创建数据目录：{error}"))?;
    let target = dir.join("state.json");
    let temp = dir.join("state.json.tmp");
    {
        let mut file = fs::File::create(&temp).map_err(|error| format!("无法写入配置：{error}"))?;
        file.write_all(data)
            .map_err(|error| format!("无法写入配置：{error}"))?;
        file.sync_all()
            .map_err(|error| format!("无法写入配置：{error}"))?;
    }
    // std::fs::rename replaces the destination atomically on the same volume
    // (MoveFileExW with MOVEFILE_REPLACE_EXISTING on Windows).
    fs::rename(&temp, &target).map_err(|error| format!("无法保存配置：{error}"))?;
    Ok(())
}

pub fn save_state(app: &tauri::AppHandle, state: &StoredState) -> Result<(), String> {
    let data =
        serde_json::to_vec_pretty(state).map_err(|error| format!("无法序列化配置：{error}"))?;
    write_state_bytes(app, &data)
}

/// Removes expired shares and returns them so callers can clean up related blobs.
pub fn prune_expired(shares: &mut Vec<ShareRecord>, now: i64) -> Vec<ShareRecord> {
    let mut kept = Vec::with_capacity(shares.len());
    let mut removed = Vec::new();
    for share in shares.drain(..) {
        if share.expires_at > now {
            kept.push(share);
        } else {
            removed.push(share);
        }
    }
    *shares = kept;
    removed
}

pub fn avatar_file(app: &tauri::AppHandle) -> Option<PathBuf> {
    let dir = app_data_dir(app).ok()?;
    let path = dir.join("avatar.png");
    path.exists().then_some(path)
}

pub fn avatar_bytes(app: &tauri::AppHandle) -> Option<Vec<u8>> {
    let path = avatar_file(app)?;
    let bytes = fs::read(path).ok()?;
    (bytes.len() <= 2 * 1024 * 1024).then_some(bytes)
}

pub fn avatar_data_url(app: &tauri::AppHandle) -> Option<String> {
    let bytes = avatar_bytes(app)?;
    use base64::Engine;
    Some(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

pub fn save_avatar_bytes(app: &tauri::AppHandle, bytes: &[u8]) -> Result<String, String> {
    if bytes.len() > MAX_AVATAR_INPUT_BYTES {
        return Err("头像文件过大".to_string());
    }
    // Apply dimension and allocation limits while decoding so a small compressed
    // image cannot expand into an unbounded in-memory bitmap.
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| format!("图片无法解析：{error}"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_AVATAR_DIMENSION);
    limits.max_image_height = Some(MAX_AVATAR_DIMENSION);
    limits.max_alloc = Some(MAX_AVATAR_ALLOC_BYTES);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|_| "图片无法解析或尺寸过大".to_string())?;
    let resized = image.thumbnail(512, 512);
    let dir = app_data_dir(app)?;
    let path = dir.join("avatar.png");
    resized
        .save_with_format(&path, image::ImageFormat::Png)
        .map_err(|error| format!("无法保存头像：{error}"))?;
    Ok(path.to_string_lossy().to_string())
}

pub fn image_mime(path: &Path) -> String {
    mime_guess::from_path(path)
        .first_or_octet_stream()
        .to_string()
}

pub fn decode_data_url(value: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;
    let payload = value
        .split_once(',')
        .map(|(_, data)| data)
        .ok_or_else(|| "invalid data URL".to_string())?;
    if payload.len() > 64 * 1024 * 1024 {
        return Err("data URL is too large".to_string());
    }
    base64::engine::general_purpose::STANDARD
        .decode(payload)
        .map_err(|_| "invalid base64 payload".to_string())
}

fn blobs_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app_data_dir(app)?.join("blobs");
    fs::create_dir_all(&dir).map_err(|error| format!("无法创建图片目录：{error}"))?;
    Ok(dir)
}

pub fn pending_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app_data_dir(app)?.join("pending");
    fs::create_dir_all(&dir).map_err(|error| format!("无法创建待分享目录：{error}"))?;
    Ok(dir)
}

/// Drops pending clipboard payloads left behind by a previous run.
pub fn cleanup_pending_dir(app: &tauri::AppHandle) {
    let Ok(dir) = pending_dir(app) else {
        return;
    };
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            if entry.file_type().map(|kind| kind.is_file()).unwrap_or(false) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// Moves a pending clipboard payload file into the managed blobs directory.
pub fn move_pending_file(
    pending_path: &Path,
    pending_dir: &Path,
    blobs_dir: &Path,
) -> Result<PathBuf, String> {
    if pending_path.as_os_str().is_empty() || pending_path.parent() != Some(pending_dir) {
        return Err("无效的待分享文件".to_string());
    }
    let dest = blobs_dir.join(format!("{}.png", crate::security::random_token(12)));
    match fs::rename(pending_path, &dest) {
        Ok(()) => Ok(dest),
        Err(_) => {
            fs::copy(pending_path, &dest).map_err(|error| format!("无法保存图片：{error}"))?;
            let _ = fs::remove_file(pending_path);
            Ok(dest)
        }
    }
}

pub fn move_pending_to_blob(app: &tauri::AppHandle, pending_path: &Path) -> Result<PathBuf, String> {
    let pending = pending_dir(app)?;
    let blobs = blobs_dir(app)?;
    move_pending_file(pending_path, &pending, &blobs)
}

/// Writes an inline attachment (e.g. clipboard screenshot) to its own blob file so the
/// binary payload stays out of state.json.
pub fn save_blob(app: &tauri::AppHandle, bytes: &[u8], extension: &str) -> Result<PathBuf, String> {
    let dir = blobs_dir(app)?;
    let path = dir.join(format!(
        "{}.{}",
        crate::security::random_token(12),
        extension
    ));
    fs::write(&path, bytes).map_err(|error| format!("无法保存图片：{error}"))?;
    Ok(path)
}

/// Deletes blob files that belong to the given (removed) shares. Only files directly
/// inside the managed blobs directory are touched.
pub fn remove_share_blobs(app: &tauri::AppHandle, shares: &[ShareRecord]) {
    let Ok(dir) = blobs_dir(app) else {
        return;
    };
    for share in shares {
        for attachment in &share.attachments {
            if attachment.path.is_empty() {
                continue;
            }
            let path = Path::new(&attachment.path);
            if path.parent() == Some(dir.as_path()) {
                let _ = fs::remove_file(path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn share(id: &str, expires_at: i64) -> ShareRecord {
        ShareRecord {
            id: id.to_string(),
            kind: "text".to_string(),
            title: String::new(),
            created_at: 0,
            expires_at,
            text: None,
            attachments: Vec::new(),
            total_size: 0,
            sender_name: "sender".to_string(),
            sender_signature: String::new(),
            sender_avatar: None,
            topbar_style: "mint".to_string(),
        }
    }

    #[test]
    fn prune_expired_removes_and_returns_expired_shares() {
        let mut shares = vec![share("a", 100), share("b", 50), share("c", 200)];
        let removed = prune_expired(&mut shares, 100);
        assert_eq!(
            removed
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b"]
        );
        assert_eq!(
            shares
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec!["c"]
        );
        assert!(prune_expired(&mut shares, 100).is_empty());
        assert_eq!(prune_expired(&mut shares, 200).len(), 1);
        assert!(shares.is_empty());
    }

    #[test]
    fn sanitize_state_clamps_invalid_config_but_keeps_valid_shares() {
        let mut state = StoredState {
            config: AppConfig::default(),
            shares: vec![share("keep", 100), share("", 100)],
        };
        state.config.port = 80;
        state.config.expiry_days = 0;
        state.config.language = "xx".to_string();
        state.config.topbar_style = "neon".to_string();
        state.config.bind_ip = "not-an-ip".to_string();
        state.config.nickname = "n".repeat(80);
        state.config.signature = "s".repeat(200);
        let sanitized = sanitize_state(state);
        assert_eq!(sanitized.config.port, 48620);
        assert_eq!(sanitized.config.expiry_days, 3);
        assert_eq!(sanitized.config.language, "en");
        assert_eq!(sanitized.config.topbar_style, "mint");
        assert_eq!(sanitized.config.bind_ip, "0.0.0.0");
        assert_eq!(sanitized.config.nickname.chars().count(), 48);
        assert_eq!(sanitized.config.signature.chars().count(), 120);
        assert_eq!(sanitized.shares.len(), 1);
        assert_eq!(sanitized.shares[0].id, "keep");
    }

    #[test]
    fn sanitize_state_keeps_valid_values_untouched() {
        let mut state = StoredState {
            config: AppConfig::default(),
            shares: vec![share("keep", 100)],
        };
        state.config.port = 8080;
        state.config.expiry_days = 30;
        state.config.language = "ja".to_string();
        state.config.topbar_style = "sunset".to_string();
        state.config.bind_ip = "192.168.1.5".to_string();
        state.config.nickname = "Peter".to_string();
        let sanitized = sanitize_state(state);
        assert_eq!(sanitized.config.port, 8080);
        assert_eq!(sanitized.config.expiry_days, 30);
        assert_eq!(sanitized.config.language, "ja");
        assert_eq!(sanitized.config.topbar_style, "sunset");
        assert_eq!(sanitized.config.bind_ip, "192.168.1.5");
        assert_eq!(sanitized.config.nickname, "Peter");
        assert_eq!(sanitized.shares.len(), 1);
    }

    #[test]
    fn sanitize_state_clears_legacy_default_signatures_but_keeps_custom_text() {
        let mut state = StoredState {
            config: AppConfig::default(),
            shares: vec![share("legacy", 100), share("custom", 100)],
        };
        state.config.signature = "文件与灵感，马上抵达。".to_string();
        state.shares[0].sender_signature = "Files and ideas, delivered instantly.".to_string();
        state.shares[1].sender_signature = "My own note".to_string();

        let sanitized = sanitize_state(state);

        assert!(sanitized.config.signature.is_empty());
        assert!(sanitized.shares[0].sender_signature.is_empty());
        assert_eq!(sanitized.shares[1].sender_signature, "My own note");
    }

    #[test]
    fn move_pending_file_moves_only_files_inside_pending_dir() {
        let pending = std::env::temp_dir().join(format!(
            "clipcast-pending-{}",
            crate::security::random_token(6)
        ));
        let blobs = std::env::temp_dir().join(format!(
            "clipcast-blobs-{}",
            crate::security::random_token(6)
        ));
        fs::create_dir_all(&pending).unwrap();
        fs::create_dir_all(&blobs).unwrap();
        let source = pending.join("token.png");
        fs::write(&source, b"image-bytes").unwrap();

        let moved = move_pending_file(&source, &pending, &blobs).unwrap();
        assert_eq!(moved.parent(), Some(blobs.as_path()));
        assert!(!source.exists());
        assert_eq!(fs::read(&moved).unwrap(), b"image-bytes");

        let outside = std::env::temp_dir().join(format!(
            "clipcast-outside-{}.png",
            crate::security::random_token(6)
        ));
        fs::write(&outside, b"other").unwrap();
        assert!(move_pending_file(&outside, &pending, &blobs).is_err());
        assert!(outside.exists());
        fs::remove_file(&outside).ok();
        fs::remove_dir_all(&pending).ok();
        fs::remove_dir_all(&blobs).ok();
    }

    #[test]
    fn decode_data_url_decodes_base64_payload() {
        use base64::Engine;
        let encoded = base64::engine::general_purpose::STANDARD.encode(b"hello");
        let url = format!("data:image/png;base64,{encoded}");
        assert_eq!(decode_data_url(&url).unwrap(), b"hello".to_vec());
        assert!(decode_data_url("no-comma").is_err());
        assert!(decode_data_url("data:image/png;base64,***").is_err());
    }
}
