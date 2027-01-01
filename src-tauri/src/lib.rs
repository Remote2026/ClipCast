mod clipboard;
mod logging;
mod models;
mod path_safety;
mod security;
mod server;
mod storage;
mod zip_stream;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use clipboard::ClipboardService;
use models::{
    AppConfig, Attachment, NetworkInterface, PendingShare, RuntimeStatus, SaveConfigInput,
    ShareRecord, ShareSummary,
};
use serde::Deserialize;
use serde_json::json;
use server::ServerRuntime;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tokio::sync::{mpsc, Mutex};

pub struct AppState {
    pub config: Mutex<AppConfig>,
    pub shares: Mutex<Vec<ShareRecord>>,
    pub clipboard: ClipboardService,
    pub server: ServerRuntime,
    pub pending_expiry: Mutex<Option<Instant>>,
    pub status_error: Mutex<Option<String>>,
}

pub fn managed_state(app: &AppHandle) -> Arc<AppState> {
    app.state::<Arc<AppState>>().inner().clone()
}

fn normalize_language(language: &str) -> &'static str {
    match language {
        "zh-CN" => "zh-CN",
        "zh-TW" => "zh-TW",
        "ja" => "ja",
        "ko" => "ko",
        "es" => "es",
        "fr" => "fr",
        "de" => "de",
        "pt" => "pt",
        "ru" => "ru",
        "id" => "id",
        "ar" => "ar",
        _ => "en",
    }
}

fn tr4(language: &str, en: &str, zh: &str, ja: &str, es: &str) -> String {
    match normalize_language(language) {
        "zh-CN" => zh,
        "ja" => ja,
        "es" => es,
        _ => en,
    }
    .to_string()
}

impl AppState {
    fn new(
        app: &AppHandle,
        event_tx: mpsc::UnboundedSender<clipboard::ClipboardEvent>,
    ) -> Arc<Self> {
        let mut loaded = storage::load_state(app);
        storage::cleanup_pending_dir(app);
        let removed = storage::prune_expired(&mut loaded.shares, chrono::Utc::now().timestamp());
        if !removed.is_empty() {
            storage::remove_share_blobs(app, &removed);
            let _ = storage::save_state(app, &loaded);
        }
        Arc::new(Self {
            config: Mutex::new(loaded.config),
            shares: Mutex::new(loaded.shares),
            clipboard: ClipboardService::new(event_tx, storage::pending_dir(app).ok()),
            server: ServerRuntime::new(),
            pending_expiry: Mutex::new(None),
            status_error: Mutex::new(None),
        })
    }
}

fn recommended_ip() -> String {
    let interfaces = list_network_interfaces();
    interfaces
        .iter()
        .find(|item| item.recommended && !item.is_virtual)
        .map(|item| item.ip.clone())
        .unwrap_or_else(|| "127.0.0.1".to_string())
}

fn list_network_interfaces() -> Vec<NetworkInterface> {
    let mut result = Vec::new();
    if let Ok(interfaces) = get_if_addrs::get_if_addrs() {
        for interface in interfaces {
            let ip = interface.ip();
            if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() {
                continue;
            }
            if !matches!(ip, std::net::IpAddr::V4(_)) {
                continue;
            }
            let name = interface.name.clone();
            let lower = name.to_lowercase();
            let virtual_markers = [
                "vpn",
                "docker",
                "wsl",
                "vethernet",
                "hyper-v",
                "vmware",
                "virtualbox",
                "tailscale",
                "zerotier",
                "wireguard",
                "tap",
                "tun",
                "loopback",
                "utun",
                "bridge",
                "bluetooth",
            ];
            let is_virtual = virtual_markers.iter().any(|marker| lower.contains(marker));
            let recommended = !is_virtual;
            result.push(NetworkInterface {
                name,
                ip: ip.to_string(),
                is_virtual,
                recommended,
            });
        }
    }
    result.sort_by(|left, right| {
        right
            .recommended
            .cmp(&left.recommended)
            .then_with(|| left.ip.cmp(&right.ip))
    });
    let mut seen = std::collections::HashSet::new();
    result.retain(|item| seen.insert(item.ip.clone()));
    result
}

/// Frontend-facing config view: never exposes the stored password hash or salt.
fn public_config(config: &AppConfig) -> serde_json::Value {
    json!({
        "port": config.port,
        "bindIp": config.bind_ip,
        "passwordEnabled": config.password_enabled,
        "passwordSet": !config.password_hash.is_empty(),
        "expiryDays": config.expiry_days,
        "topbarStyle": config.topbar_style,
        "nickname": config.nickname,
        "signature": config.signature,
        "avatarPath": config.avatar_path,
        "autostart": config.autostart,
        "paused": config.paused,
        "language": config.language,
    })
}

#[tauri::command]
async fn get_app_snapshot(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
) -> Result<serde_json::Value, String> {
    let config = state.config.lock().await.clone();
    let now = chrono::Utc::now().timestamp();
    let removed = {
        let mut shares = state.shares.lock().await;
        storage::prune_expired(&mut shares, now)
    };
    if !removed.is_empty() {
        storage::remove_share_blobs(&app, &removed);
        state.persist(&app).await?;
    }
    let status = runtime_status(&state, &config).await;
    let share_summaries = {
        let shares = state.shares.lock().await;
        summaries(&shares, &status)
    };
    let interfaces = list_network_interfaces();
    let avatar = storage::avatar_data_url(&app);
    Ok(json!({
        "config": public_config(&config),
        "shares": share_summaries,
        "status": status,
        "interfaces": interfaces,
        "avatarData": avatar,
    }))
}

fn summaries(shares: &[ShareRecord], status: &RuntimeStatus) -> Vec<ShareSummary> {
    let base = status
        .url
        .clone()
        .unwrap_or_else(|| format!("http://127.0.0.1:{}", status.port));
    shares
        .iter()
        .map(|share| ShareSummary {
            id: share.id.clone(),
            kind: share.kind.clone(),
            title: share.title.clone(),
            created_at: share.created_at,
            expires_at: share.expires_at,
            total_size: share.total_size,
            item_count: share.attachments.len(),
            url: format!("{base}/share/{}", share.id),
        })
        .collect()
}

async fn runtime_status(state: &Arc<AppState>, config: &AppConfig) -> RuntimeStatus {
    let active_links = state.shares.lock().await.len();
    let listener_active = state.server.listener.lock().await.is_some();
    let bound = state.server.bind_addr.lock().await;
    let bound_ip = bound
        .map(|addr| addr.ip().to_string())
        .unwrap_or_else(|| config.bind_ip.clone());
    drop(bound);
    let status = RuntimeStatus {
        running: !config.paused && listener_active,
        bind_ip: bound_ip.clone(),
        port: config.port,
        url: listener_active.then(|| display_base_url(&bound_ip, config.port)),
        last_error: state.status_error.lock().await.clone(),
        active_links,
    };
    status
}

fn display_base_url(bind_ip: &str, port: u16) -> String {
    let host = if bind_ip == "0.0.0.0" || bind_ip.is_empty() {
        recommended_ip()
    } else {
        bind_ip.to_string()
    };
    format!("http://{host}:{port}")
}

#[tauri::command]
async fn save_config(app: AppHandle, input: SaveConfigInput) -> Result<serde_json::Value, String> {
    let state = managed_state(&app);
    let previous = state.config.lock().await.clone();
    let language = input.language.as_str();
    if input.port < 1024 {
        return Err(tr4(
            language,
            "Port must be at least 1024",
            "监听端口必须大于等于 1024",
            "ポートは 1024 以上にしてください",
            "El puerto debe ser al menos 1024",
        ));
    }
    if !(1..=365).contains(&input.expiry_days) {
        return Err(tr4(
            language,
            "Link lifetime must be between 1 and 365 days",
            "链接有效期需要在 1 到 365 天之间",
            "有効期限は 1〜365 日にしてください",
            "La duración debe estar entre 1 y 365 días",
        ));
    }
    if !storage::TOPBAR_STYLES.contains(&input.topbar_style.as_str()) {
        return Err(tr4(
            language,
            "Unsupported topbar style",
            "不支持的 Topbar 风格",
            "未対応のトップバースタイルです",
            "Estilo de barra no compatible",
        ));
    }
    if !storage::SUPPORTED_LANGUAGES.contains(&language) {
        return Err("Unsupported language".to_string());
    }
    if input.nickname.chars().count() > 48 || input.signature.chars().count() > 120 {
        return Err(tr4(
            language,
            "Nickname or signature is too long",
            "昵称或签名过长",
            "ニックネームまたは署名が長すぎます",
            "El apodo o la firma son demasiado largos",
        ));
    }
    let mut next = input.clone().into_config(&previous)?;
    if input.bind_ip != "0.0.0.0"
        && !list_network_interfaces()
            .iter()
            .any(|item| item.ip == input.bind_ip)
    {
        return Err(tr4(
            language,
            "The selected network interface is unavailable",
            "所选网卡 IP 当前不可用",
            "選択したネットワークインターフェースは利用できません",
            "La interfaz de red seleccionada no está disponible",
        ));
    }
    if input.autostart != previous.autostart {
        use tauri_plugin_autostart::ManagerExt;
        if input.autostart {
            if cfg!(debug_assertions) {
                // A dev build must not overwrite the Run entry with its own
                // debug exe; the release app re-registers on next launch.
                logging::info("config", "autostart_registration_skipped reason=dev_build");
            } else {
                app.autolaunch().enable().map_err(|error| {
                    format!(
                        "{}: {error}",
                        tr4(
                            language,
                            "Could not enable start with system",
                            "无法开启开机自启",
                            "自動起動を有効にできません",
                            "No se pudo activar el inicio con el sistema",
                        )
                    )
                })?;
            }
        } else {
            app.autolaunch().disable().map_err(|error| {
                format!(
                    "{}: {error}",
                    tr4(
                        language,
                        "Could not disable start with system",
                        "无法关闭开机自启",
                        "自動起動を無効にできません",
                        "No se pudo desactivar el inicio con el sistema",
                    )
                )
            })?;
        }
        next.autostart = input.autostart;
    }
    let listener_active = state.server.listener.lock().await.is_some();
    let needs_restart = next.port != previous.port
        || next.bind_ip != previous.bind_ip
        || next.paused != previous.paused
        // Retry when a previous bind attempt failed or the listener is otherwise down.
        || (!next.paused && !listener_active);
    let password_changed = next.password_enabled != previous.password_enabled
        || next.password_hash != previous.password_hash;
    {
        let mut config = state.config.lock().await;
        *config = next.clone();
    }
    state.clipboard.set_paused(next.paused);
    if !next.paused {
        // The watcher may have never been started (e.g. the app launched
        // while paused); start() is idempotent.
        if let Err(error) = state.clipboard.start() {
            logging::error("clipboard", &error);
        }
    }
    if password_changed {
        state.server.sessions.lock().await.clear();
        *state.server.auth_throttle.lock().await = security::AuthThrottle::new();
    }
    state.persist(&app).await?;
    logging::info(
        "config",
        format!(
            "saved port={} bind_ip={} paused={} autostart={} language={}",
            next.port, next.bind_ip, next.paused, next.autostart, next.language
        ),
    );
    let _ = set_tray_menu(&app, &next.language, next.paused);
    apply_pause_icon(&app, next.paused);
    let _ = app.emit("clipcast://state-changed", ());
    let _ = app.emit("clipcast://pending-changed", ());
    if needs_restart && !next.paused {
        start_server_with_state(&state, app.clone()).await?;
    } else if next.paused {
        state.server.stop().await;
    }
    let status = runtime_status(&state, &next).await;
    Ok(json!({
        "config": public_config(&next),
        "status": status,
        "avatarData": storage::avatar_data_url(&app),
    }))
}

impl SaveConfigInput {
    fn into_config(self, previous: &AppConfig) -> Result<AppConfig, String> {
        let mut config = previous.clone();
        let language = self.language.clone();
        config.port = self.port;
        config.bind_ip = self.bind_ip;
        config.expiry_days = self.expiry_days;
        config.topbar_style = self.topbar_style;
        config.nickname = self.nickname.trim().to_string();
        config.signature = self.signature.trim().to_string();
        config.autostart = self.autostart;
        config.paused = self.paused;
        config.language = self.language;
        if config.nickname.is_empty() {
            config.nickname = "ClipCast".to_string();
        }
        if self.password_enabled {
            config.password_enabled = true;
            match self.password.as_deref() {
                Some(password) if !password.is_empty() => {
                    if password.chars().count() < 4 {
                        return Err(tr4(
                            &language,
                            "Password must be at least 4 characters",
                            "访问密码至少 4 位",
                            "パスワードは 4 文字以上にしてください",
                            "La contraseña debe tener al menos 4 caracteres",
                        ));
                    }
                    let salt = security::random_token(16);
                    let hash = security::hash_password(password, &salt);
                    config.password_salt = salt;
                    config.password_hash = hash;
                }
                _ => {
                    if config.password_hash.is_empty() {
                        return Err(tr4(
                            &language,
                            "Set a password to enable link protection",
                            "开启共享密码后需要设置密码",
                            "共有パスワードを有効にするにはパスワードを設定してください",
                            "Establece una contraseña para activar la protección",
                        ));
                    }
                }
            }
        } else {
            config.password_enabled = false;
            config.password_hash.clear();
            config.password_salt.clear();
        }
        Ok(config)
    }
}

/// Persists new avatar bytes and keeps config.avatar_path pointing at them.
async fn store_avatar(
    state: &State<'_, Arc<AppState>>,
    app: &AppHandle,
    bytes: &[u8],
) -> Result<String, String> {
    storage::save_avatar_bytes(app, bytes)?;
    let avatar_path = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("无法定位数据目录：{error}"))?
        .join("avatar.png")
        .to_string_lossy()
        .to_string();
    {
        let mut config = state.config.lock().await;
        config.avatar_path = Some(avatar_path.clone());
    }
    state.persist(app).await?;
    Ok(avatar_path)
}

#[tauri::command]
async fn choose_avatar(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .add_filter("图片", &["png", "jpg", "jpeg", "webp", "bmp", "gif"])
        .blocking_pick_file();
    let Some(file_path) = picked else {
        return Ok(None);
    };
    let path = file_path
        .into_path()
        .map_err(|_| "无法读取选择的图片".to_string())?;
    let metadata = std::fs::metadata(&path).map_err(|error| format!("无法读取图片：{error}"))?;
    if metadata.len() > 8 * 1024 * 1024 {
        return Err("头像文件过大".to_string());
    }
    let bytes = std::fs::read(&path).map_err(|error| format!("无法读取图片：{error}"))?;
    store_avatar(&state, &app, &bytes).await?;
    Ok(storage::avatar_data_url(&app))
}

#[derive(Deserialize)]
struct AvatarInput {
    data_url: String,
}

#[tauri::command]
async fn save_avatar_data(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    input: AvatarInput,
) -> Result<String, String> {
    use base64::Engine;
    let payload = input
        .data_url
        .split_once(',')
        .map(|(_, data)| data)
        .ok_or_else(|| "头像数据格式无效".to_string())?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .map_err(|_| "头像数据无法解码".to_string())?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("头像文件过大".to_string());
    }
    store_avatar(&state, &app, &bytes).await?;
    Ok(storage::avatar_data_url(&app).unwrap_or_default())
}

#[tauri::command]
async fn accept_pending(app: AppHandle) -> Result<serde_json::Value, String> {
    let state = managed_state(&app);
    let (base, language) = {
        let config = state.config.lock().await.clone();
        let status = runtime_status(&state, &config).await;
        (status.url, config.language)
    };
    let Some(base) = base else {
        return Err(tr4(
            &language,
            "The sharing service is not listening",
            "分享服务未在监听，请检查端口或先恢复监听",
            "共有サービスが待機していません",
            "El servicio para compartir no está escuchando",
        ));
    };
    let pending = state
        .clipboard
        .take_pending()
        .ok_or_else(|| "没有待确认的剪贴板内容".to_string())?;
    let share = create_share(&state, &app, pending).await?;
    logging::info(
        "share",
        format!(
            "created kind={} items={} bytes={}",
            share.kind,
            share.attachments.len(),
            share.total_size
        ),
    );
    let _ = app.emit("clipcast://links-changed", ());
    Ok(json!({
        "share": share,
        "url": format!("{base}/share/{}", share.id),
    }))
}

#[tauri::command]
async fn discard_pending(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let discarded = state.clipboard.discard_pending().is_some();
    *state.pending_expiry.lock().await = None;
    destroy_popup(&state.app_handle());
    logging::info(
        "popup",
        format!("pending_discarded had_pending={discarded}"),
    );
    Ok(())
}

impl AppState {
    fn app_handle(&self) -> AppHandle {
        APP_HANDLE.get().expect("app handle initialized").clone()
    }

    /// Serializes and writes the persisted state directly under lock, avoiding
    /// a full clone of the share list. Lock order (shares → config) matches
    /// server::cleanup_expired to prevent deadlock.
    pub(crate) async fn persist(&self, app: &AppHandle) -> Result<(), String> {
        let data = {
            let shares = self.shares.lock().await;
            let config = self.config.lock().await;
            serde_json::to_vec_pretty(&storage::StoredStateRef {
                config: &config,
                shares: &shares,
            })
            .map_err(|error| format!("无法序列化配置：{error}"))?
        };
        storage::write_state_bytes(app, &data)
    }
}

static APP_HANDLE: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

async fn create_share(
    state: &Arc<AppState>,
    app: &AppHandle,
    pending: PendingShare,
) -> Result<ShareRecord, String> {
    let config = state.config.lock().await.clone();
    let now = chrono::Utc::now().timestamp();
    let expires_at = now + (config.expiry_days.max(1) as i64) * 86_400;
    let pending_dir = storage::pending_dir(app).ok();
    let attachments = pending
        .items
        .into_iter()
        .map(|item| {
            let mut path = item.path;
            let mut inline_data = item.inline_data;
            let mut is_image = item.is_image;
            let mut mime = item.mime;
            let is_pending_payload = pending_dir
                .as_ref()
                .map(|dir| !path.is_empty() && Path::new(&path).parent() == Some(dir.as_path()))
                .unwrap_or(false);
            if is_pending_payload {
                // Clipboard screenshots are already stored on disk as pending payload
                // files; move them into the blobs directory and drop the thumbnail.
                match storage::move_pending_to_blob(app, Path::new(&path)) {
                    Ok(blob_path) => {
                        path = blob_path.to_string_lossy().to_string();
                        inline_data = None;
                        is_image = true;
                        mime = "image/png".to_string();
                    }
                    Err(error) => {
                        logging::warn("share", format!("pending_blob_move_failed error={error}"));
                    }
                }
            } else if let Some(data) = inline_data.take() {
                // Legacy pending payloads carried a full base64 data URL.
                match storage::decode_data_url(&data)
                    .and_then(|bytes| storage::save_blob(app, &bytes, "png"))
                {
                    Ok(blob_path) => {
                        path = blob_path.to_string_lossy().to_string();
                        is_image = true;
                        mime = "image/png".to_string();
                    }
                    Err(_) => inline_data = Some(data),
                }
            }
            Attachment {
                id: security::random_token(10),
                name: item.name,
                path,
                size: item.size,
                is_dir: item.is_dir,
                is_image,
                mime,
                inline_data,
            }
        })
        .collect::<Vec<_>>();
    let share = ShareRecord {
        id: security::random_token(16),
        kind: pending.kind,
        title: pending.title,
        created_at: now,
        expires_at,
        text: pending.text,
        attachments,
        total_size: pending.total_size,
        sender_name: config.nickname.clone(),
        sender_signature: config.signature.clone(),
        // Shared avatars fall back to the current avatar file at serve time, so the
        // avatar is not duplicated into every share record.
        sender_avatar: None,
        topbar_style: config.topbar_style.clone(),
    };
    let expired = {
        let mut shares = state.shares.lock().await;
        shares.insert(0, share.clone());
        storage::prune_expired(&mut shares, now)
    };
    storage::remove_share_blobs(app, &expired);
    state.persist(app).await?;
    Ok(share)
}

#[tauri::command]
async fn copy_share_link(state: State<'_, Arc<AppState>>, url: String) -> Result<(), String> {
    use clipboard_rs::{Clipboard, ClipboardContext};
    let context = ClipboardContext::new().map_err(|error| format!("剪贴板不可用：{error}"))?;
    context
        .set_text(url.clone())
        .map_err(|error| format!("无法拷贝链接：{error}"))?;
    state.clipboard.mark_own_write(&url);
    Ok(())
}

#[tauri::command]
async fn set_popup_focusable(app: AppHandle, focusable: bool) -> Result<(), String> {
    if let Some(popup) = app.get_webview_window("popup") {
        if focusable {
            let _ = popup.set_focusable(true);
            let _ = popup.set_focus();
        } else {
            let _ = popup.set_focusable(false);
        }
    }
    Ok(())
}

#[tauri::command]
async fn revoke_share(
    state: State<'_, Arc<AppState>>,
    app: AppHandle,
    id: String,
) -> Result<(), String> {
    let removed_shares = {
        let mut shares = state.shares.lock().await;
        let mut removed = Vec::new();
        shares.retain(|share| {
            if share.id == id {
                removed.push(share.clone());
                false
            } else {
                true
            }
        });
        removed
    };
    if removed_shares.is_empty() {
        return Err("链接不存在".to_string());
    }
    storage::remove_share_blobs(&app, &removed_shares);
    state.persist(&app).await?;
    let _ = app.emit("clipcast://links-changed", ());
    Ok(())
}

#[tauri::command]
async fn get_popup_context(state: State<'_, Arc<AppState>>) -> Result<serde_json::Value, String> {
    let pending = state.clipboard.get_pending();
    let language = normalize_language(&state.config.lock().await.language);
    Ok(json!({
        "pending": pending,
        "language": language,
    }))
}

#[tauri::command]
async fn pause_popup_timer(
    state: State<'_, Arc<AppState>>,
    paused: bool,
    remaining_ms: Option<u64>,
) -> Result<(), String> {
    let mut expiry = state.pending_expiry.lock().await;
    if paused {
        *expiry = None;
    } else if state.clipboard.get_pending().is_some() {
        let remaining = Duration::from_millis(remaining_ms.unwrap_or(3000).clamp(100, 10_000));
        *expiry = Some(Instant::now() + remaining);
    }
    Ok(())
}

#[tauri::command]
async fn open_external(app: AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|error| format!("无法打开浏览器：{error}"))
}

#[tauri::command]
async fn open_main_window(app: AppHandle) -> Result<(), String> {
    show_main(&app);
    Ok(())
}

async fn start_server_with_state(state: &Arc<AppState>, app: AppHandle) -> Result<(), String> {
    match state.server.start(app, state.clone()).await {
        Ok(()) => {
            *state.status_error.lock().await = None;
            Ok(())
        }
        Err(error) => {
            *state.status_error.lock().await = Some(error.clone());
            Err(error)
        }
    }
}

/// WebView2 browser args (only takes effect on Windows; ignored elsewhere).
/// Setting these replaces the wry defaults, so the default feature disables
/// are repeated. GPU acceleration is intentionally disabled: the UI is
/// form-like with no animations, and the user prefers ~50 MB lower memory
/// (no GPU process) over compositing smoothness.
const WEBVIEW_BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-component-update --disable-default-apps --disable-gpu --mute-audio";

fn apply_webview_args(
    builder: tauri::WebviewWindowBuilder<'_, tauri::Wry, AppHandle<tauri::Wry>>,
) -> tauri::WebviewWindowBuilder<'_, tauri::Wry, AppHandle<tauri::Wry>> {
    builder.additional_browser_args(WEBVIEW_BROWSER_ARGS)
}

fn create_popup_window(app: &AppHandle) -> Result<tauri::WebviewWindow, String> {
    let builder = apply_webview_args(
        tauri::WebviewWindowBuilder::new(
            app,
            "popup",
            tauri::WebviewUrl::App("index.html".into()),
        )
        .title("ClipCast Quick Share")
        .inner_size(340.0, 160.0)
        .min_inner_size(340.0, 160.0)
        .max_inner_size(340.0, 160.0)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(false)
        .transparent(true)
        .shadow(true)
        .visible(false),
    );
    builder
        .build()
        .map_err(|error| format!("popup window create failed: {error}"))
}

/// Destroys the popup webview so the idle WebView2 renderer process is released.
fn destroy_popup(app: &AppHandle) {
    if let Some(popup) = app.get_webview_window("popup") {
        let _ = popup.hide();
        if let Err(error) = popup.destroy() {
            logging::warn("popup", format!("destroy_failed error={error}"));
        }
    }
}

fn show_popup(app: &AppHandle, kind: &str, reason: &str) -> Result<(), String> {
    let popup = match app.get_webview_window("popup") {
        Some(window) => window,
        None => create_popup_window(app).map_err(|message| {
            logging::error("popup", &message);
            message
        })?,
    };
    let size = popup.outer_size().ok();
    let width = size.map(|value| value.width as i32).unwrap_or(340);
    let height = size.map(|value| value.height as i32).unwrap_or(160);
    let monitor = app
        .primary_monitor()
        .ok()
        .flatten()
        .or_else(|| popup.current_monitor().ok().flatten());
    let mut position = None;
    if let Some(monitor) = monitor {
        let area = monitor.work_area();
        let margin = 14;
        let x = area.position.x + area.size.width as i32 - width - margin;
        #[cfg(target_os = "macos")]
        let y = area.position.y + margin;
        #[cfg(not(target_os = "macos"))]
        let y = area.position.y + area.size.height as i32 - height - margin;
        match popup.set_position(tauri::PhysicalPosition::new(x, y)) {
            Ok(()) => position = Some((x, y)),
            Err(error) => logging::warn("popup", format!("position_failed error={error}")),
        }
    }
    if let Err(error) = popup.set_focusable(false) {
        logging::warn("popup", format!("set_focusable_failed error={error}"));
    }
    popup.show().map_err(|error| {
        let message = format!("popup show failed: {error}");
        logging::error("popup", &message);
        message
    })?;
    if let Err(error) = app.emit("clipcast://pending-changed", json!({"shown": true})) {
        logging::warn("popup", format!("pending_event_failed error={error}"));
    }
    match position {
        Some((x, y)) => logging::info(
            "popup",
            format!("shown kind={kind} reason={reason} position={x},{y} size={width}x{height}"),
        ),
        None => logging::warn(
            "popup",
            format!("shown_without_position kind={kind} reason={reason} size={width}x{height}"),
        ),
    }
    Ok(())
}

fn show_main(app: &AppHandle) {
    // The settings window is destroyed when closed to tray to release its
    // webview renderer; rebuild it on demand from the tray.
    let window = match app.get_webview_window("main") {
        Some(window) => window,
        None => match create_main_window(app) {
            Ok(window) => window,
            Err(error) => {
                logging::error("main", &error);
                return;
            }
        },
    };
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

fn create_main_window(app: &AppHandle) -> Result<tauri::WebviewWindow, String> {
    let builder = apply_webview_args(
        tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::App("index.html".into()))
            .title("ClipCast")
            .inner_size(1180.0, 760.0)
            .min_inner_size(980.0, 660.0)
            .center()
            .resizable(true),
    );
    let window = builder
        .build()
        .map_err(|error| format!("main window create failed: {error}"))?;
    let (language, paused) = tauri::async_runtime::block_on(async {
        let state = app.state::<Arc<AppState>>();
        let config = state.config.lock().await;
        (config.language.clone(), config.paused)
    });
    install_taskbar_quit_menu(&window, &language);
    let _ = window.set_icon(app_icon_with_pause_state(paused));
    Ok(window)
}

/// Windows: add a "Quit" entry to the main window's system menu, which is
/// shown by right-clicking the app's taskbar button (and by Alt+Space).
/// Tauri exposes no API for this, so the menu is extended via Win32 and the
/// window is subclassed to handle the custom WM_SYSCOMMAND id.
#[cfg(windows)]
mod system_menu_quit {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, GetSystemMenu, MF_SEPARATOR, MF_STRING, WM_SYSCOMMAND,
    };

    /// Custom WM_SYSCOMMAND id; low nibble is zero so `& 0xFFF0` keeps it.
    const ID_TASKBAR_QUIT: usize = 0x1090;
    const SUBCLASS_ID: usize = 0x4343;

    pub fn install(hwnd_value: isize, label: &str) {
        let hwnd = HWND(hwnd_value as *mut core::ffi::c_void);
        let label_wide: Vec<u16> = label.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let menu = GetSystemMenu(hwnd, false);
            if menu.is_invalid() {
                return;
            }
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                ID_TASKBAR_QUIT,
                PCWSTR::from_raw(label_wide.as_ptr()),
            );
            let _ = SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, 0);
        }
    }

    unsafe extern "system" fn subclass_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _subclass_id: usize,
        _ref_data: usize,
    ) -> LRESULT {
        if message == WM_SYSCOMMAND && wparam.0 & 0xFFF0 == ID_TASKBAR_QUIT {
            if let Some(app) = crate::APP_HANDLE.get() {
                crate::logging::info("main", "quit_from_taskbar_system_menu");
                app.exit(0);
            }
            return LRESULT(0);
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}

fn install_taskbar_quit_menu(window: &tauri::WebviewWindow, language: &str) {
    #[cfg(windows)]
    {
        let label = tray_menu_labels(language, false).2;
        match window.hwnd() {
            Ok(hwnd) => system_menu_quit::install(hwnd.0 as isize, &label),
            Err(error) => logging::warn("main", format!("hwnd_not_found error={error}")),
        }
    }
}

/// Tray menu labels; the pause item shows the action to perform next
/// ("暂停" while listening, "恢复" while paused).
const APP_ICON_PNG: &[u8] = include_bytes!("../icons/32x32.png");

/// App icon overlay: while paused, the icon is rendered in grayscale
/// (tray + taskbar) so the paused state is visible at a glance; when not
/// paused the original colored icon is returned untouched.
fn app_icon_with_pause_state(paused: bool) -> tauri::image::Image<'static> {
    let image = image::load_from_memory(APP_ICON_PNG)
        .expect("bundled app icon must decode")
        .to_rgba8();
    let (width, height) = image.dimensions();
    let mut rgba = image.into_raw();
    if paused {
        for pixel in rgba.chunks_exact_mut(4) {
            let luma = ((pixel[0] as u32 * 299 + pixel[1] as u32 * 587 + pixel[2] as u32 * 114)
                / 1000) as u8;
            pixel[0] = luma;
            pixel[1] = luma;
            pixel[2] = luma;
        }
    }
    tauri::image::Image::new_owned(rgba, width, height)
}

/// Sync the pause indicator to both the tray icon and the main window icon
/// (taskbar/title bar).
fn apply_pause_icon(app: &AppHandle, paused: bool) {
    let icon = app_icon_with_pause_state(paused);
    if let Some(tray) = app.tray_by_id("clipcast-tray") {
        let _ = tray.set_icon(Some(icon.clone()));
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_icon(icon);
    }
}

fn tray_menu_labels(language: &str, paused: bool) -> (&'static str, &'static str, &'static str) {
    match normalize_language(language) {
        "zh-CN" => ("打开 ClipCast", if paused { "恢复" } else { "暂停" }, "退出"),
        "zh-TW" => ("開啟 ClipCast", if paused { "恢復" } else { "暫停" }, "結束"),
        "ja" => ("ClipCast を開く", if paused { "再開" } else { "一時停止" }, "終了"),
        "ko" => ("ClipCast 열기", if paused { "재개" } else { "일시정지" }, "종료"),
        "es" => ("Abrir ClipCast", if paused { "Reanudar" } else { "Pausar" }, "Salir"),
        "fr" => (
            "Ouvrir ClipCast",
            if paused { "Reprendre" } else { "Suspendre" },
            "Quitter",
        ),
        "de" => (
            "ClipCast öffnen",
            if paused { "Fortsetzen" } else { "Pausieren" },
            "Beenden",
        ),
        "pt" => ("Abrir ClipCast", if paused { "Retomar" } else { "Pausar" }, "Sair"),
        "ru" => (
            "Открыть ClipCast",
            if paused { "Продолжить" } else { "Пауза" },
            "Выход",
        ),
        "id" => ("Buka ClipCast", if paused { "Lanjutkan" } else { "Jeda" }, "Keluar"),
        "ar" => ("فتح ClipCast", if paused { "استئناف" } else { "إيقاف" }, "خروج"),
        _ => ("Open ClipCast", if paused { "Resume" } else { "Pause" }, "Quit"),
    }
}

fn set_tray_menu(app: &AppHandle, language: &str, paused: bool) -> tauri::Result<()> {
    let (open_label, pause_label, quit_label) = tray_menu_labels(language, paused);
    let open = MenuItem::with_id(app, "open", open_label, true, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause", pause_label, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", quit_label, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &pause, &quit])?;
    if let Some(tray) = app.tray_by_id("clipcast-tray") {
        tray.set_menu(Some(menu))?;
    }
    Ok(())
}

fn setup_tray(app: &tauri::App, language: &str, paused: bool) -> tauri::Result<()> {
    set_tray_menu(app.handle(), language, paused)?;
    if let Some(tray) = app.tray_by_id("clipcast-tray") {
        let handle = app.handle().clone();
        tray.on_menu_event(move |app, event| match event.id.as_ref() {
            "open" => show_main(app),
            "pause" => {
                let state = app.state::<Arc<AppState>>().inner().clone();
                let handle = handle.clone();
                tauri::async_runtime::spawn(async move {
                    let mut config = state.config.lock().await.clone();
                    config.paused = !config.paused;
                    {
                        let mut stored = state.config.lock().await;
                        *stored = config.clone();
                    }
                    let _ = state.persist(&handle).await;
                    if config.paused {
                        state.clipboard.set_paused(true);
                        state.server.stop().await;
                    } else {
                        state.clipboard.set_paused(false);
                        // The watcher may have never been started (e.g. the
                        // app launched while paused); start() is idempotent.
                        if let Err(error) = state.clipboard.start() {
                            logging::error("clipboard", &error);
                        }
                        let _ = start_server_with_state(&state, handle.clone()).await;
                    }
                    logging::info(
                        "tray",
                        format!("listening_toggled paused={}", config.paused),
                    );
                    // Rebuild the tray menu so the item label flips between
                    // "Pause" and "Resume" to reflect the current state.
                    let _ = set_tray_menu(&handle, &config.language, config.paused);
                    apply_pause_icon(&handle, config.paused);
                    let _ = handle.emit("clipcast://state-changed", ());
                });
            }
            "quit" => app.exit(0),
            _ => {}
        });
        tray.on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    }
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .app_name("ClipCast")
                .arg("--background")
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            get_app_snapshot,
            save_config,
            choose_avatar,
            save_avatar_data,
            accept_pending,
            discard_pending,
            copy_share_link,
            revoke_share,
            get_popup_context,
            pause_popup_timer,
            open_external,
            open_main_window,
            set_popup_focusable
        ])
        .setup(|app| {
            if let Ok(dir) = storage::app_data_dir(app.handle()) {
                match logging::init(&dir) {
                    Ok(path) => logging::info(
                        "app",
                        format!(
                            "starting version={} log_file={}",
                            env!("CARGO_PKG_VERSION"),
                            path.display()
                        ),
                    ),
                    Err(error) => eprintln!("clipcast logging init failed: {error}"),
                }
            }
            let (event_tx, mut event_rx) = mpsc::unbounded_channel::<clipboard::ClipboardEvent>();
            let state = AppState::new(app.handle(), event_tx);
            APP_HANDLE.set(app.handle().clone()).ok();
            app.manage(state.clone());
            let handle = app.handle().clone();
            let config =
                tauri::async_runtime::block_on(async { state.config.lock().await.clone() });
            logging::info(
                "app",
                format!(
                    "config port={} bind_ip={} paused={} autostart={} language={}",
                    config.port, config.bind_ip, config.paused, config.autostart, config.language
                ),
            );
            setup_tray(app, &config.language, config.paused)?;
            apply_pause_icon(app.handle(), config.paused);
            // Hook the main window's taskbar system menu (Quit entry), and
            // honor `--background` (autostart) by starting silently in the tray.
            let start_in_background = std::env::args().any(|arg| arg == "--background");
            if let Some(window) = app.get_webview_window("main") {
                install_taskbar_quit_menu(&window, &config.language);
                if start_in_background {
                    let _ = window.hide();
                    let _ = window.destroy();
                    logging::info("main", "background_start webview_destroyed");
                }
            }
            if config.autostart {
                if cfg!(debug_assertions) {
                    logging::info(
                        "app",
                        "autostart_registration_skipped reason=dev_build_to_avoid_overwriting_release_entry",
                    );
                } else {
                    use tauri_plugin_autostart::ManagerExt;
                    if let Err(error) = app.autolaunch().enable() {
                        logging::warn("app", format!("autostart_enable_failed error={error}"));
                    }
                }
            }
            state.clipboard.set_paused(config.paused);
            if !config.paused {
                if let Err(error) = state.clipboard.start() {
                    logging::error("clipboard", &error);
                }
            } else {
                logging::info("clipboard", "watcher_not_started reason=paused");
            }
            let startup_state = state.clone();
            let startup_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                if !startup_state.config.lock().await.paused {
                    if let Err(error) =
                        start_server_with_state(&startup_state, startup_handle.clone()).await
                    {
                        logging::error("server", &error);
                    }
                }
                let _ = startup_handle.emit("clipcast://state-changed", ());
                server::start_background_maintenance(startup_state.clone(), startup_handle).await;
            });

            let event_state = state.clone();
            let event_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                while let Some(event) = event_rx.recv().await {
                    if event.kind.is_empty() {
                        continue;
                    }
                    logging::info(
                        "event",
                        format!(
                            "clipboard_event kind={} reason={}",
                            event.kind, event.reason
                        ),
                    );
                    *event_state.pending_expiry.lock().await =
                        Some(Instant::now() + Duration::from_secs(3));
                    if let Err(error) = show_popup(&event_handle, &event.kind, &event.reason) {
                        logging::error("popup", &error);
                    }
                }
            });

            let timer_state = state.clone();
            let timer_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut ticker = tokio::time::interval(Duration::from_millis(100));
                loop {
                    ticker.tick().await;
                    let expired = {
                        let mut expiry = timer_state.pending_expiry.lock().await;
                        match *expiry {
                            Some(deadline) if Instant::now() >= deadline => {
                                *expiry = None;
                                true
                            }
                            _ => false,
                        }
                    };
                    if expired {
                        let _ = timer_state.clipboard.discard_pending();
                        destroy_popup(&timer_handle);
                        logging::info("popup", "expired after 3000ms without action");
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    // Close-to-tray destroys the webview so the idle renderer
                    // process is released; the window is rebuilt on demand.
                    api.prevent_close();
                    let _ = window.hide();
                    let handle = window.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(error) = handle.destroy() {
                            logging::warn(
                                "main",
                                format!("destroy_on_close_failed error={error}"),
                            );
                        } else {
                            logging::info("main", "closed_to_tray webview_destroyed");
                        }
                    });
                }
            }
            if window.label() == "popup" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building ClipCast")
        .run(|_app_handle, event| {
            // With every window destroyed (close-to-tray), keep the tray-only
            // app alive. Explicit quit still exits: app.exit() sets the code.
            if let tauri::RunEvent::ExitRequested { code, api, .. } = event {
                if code.is_none() {
                    api.prevent_exit();
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(password_enabled: bool, password: Option<&str>) -> SaveConfigInput {
        SaveConfigInput {
            port: 48620,
            bind_ip: "0.0.0.0".to_string(),
            password_enabled,
            password: password.map(str::to_string),
            expiry_days: 3,
            topbar_style: "mint".to_string(),
            nickname: "Peter".to_string(),
            signature: "sig".to_string(),
            autostart: false,
            paused: false,
            language: "en".to_string(),
        }
    }

    fn config_with_password() -> AppConfig {
        AppConfig {
            password_enabled: true,
            password_hash: "stored-hash".to_string(),
            password_salt: "stored-salt".to_string(),
            ..AppConfig::default()
        }
    }

    #[test]
    fn empty_password_string_cannot_enable_password_without_stored_hash() {
        let result = input(true, Some("")).into_config(&AppConfig::default());
        assert!(result.is_err());
    }

    #[test]
    fn enabling_password_without_any_password_is_rejected() {
        let result = input(true, None).into_config(&AppConfig::default());
        assert!(result.is_err());
    }

    #[test]
    fn password_minimum_counts_characters_not_bytes() {
        // Two CJK characters are six UTF-8 bytes but only two characters.
        let result = input(true, Some("密码")).into_config(&AppConfig::default());
        assert!(result.is_err());
    }

    #[test]
    fn valid_password_is_hashed_with_fresh_salt() {
        let config = input(true, Some("s3cret"))
            .into_config(&AppConfig::default())
            .unwrap();
        assert!(config.password_enabled);
        assert!(!config.password_hash.is_empty());
        assert!(!config.password_salt.is_empty());
        assert_ne!(config.password_hash, "s3cret");
    }

    #[test]
    fn empty_password_keeps_existing_hash() {
        let config = input(true, Some(""))
            .into_config(&config_with_password())
            .unwrap();
        assert_eq!(config.password_hash, "stored-hash");
        assert_eq!(config.password_salt, "stored-salt");
    }

    #[test]
    fn disabling_password_clears_hash_and_salt() {
        let config = input(false, None)
            .into_config(&config_with_password())
            .unwrap();
        assert!(!config.password_enabled);
        assert!(config.password_hash.is_empty());
        assert!(config.password_salt.is_empty());
    }
}
