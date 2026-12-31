use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::header::{
    ACCEPT_RANGES, CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE,
    COOKIE, RANGE, SET_COOKIE,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use std::io::SeekFrom;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::sync::Mutex;

use crate::logging;
use crate::models::{AuthRequest, AuthResponse, BrowserNode, ErrorBody, SharePublic};
use crate::path_safety::{
    is_previewable_image, is_previewable_text, list_directory, preview_kind, resolve_download_path,
    resolve_in_root,
};
use crate::security::{
    constant_time_eq, hash_password, random_token, safe_header_value, sha256_hex, AuthThrottle,
};
use crate::storage::{avatar_data_url, decode_data_url, image_mime, prune_expired, save_state};
use crate::zip_stream::{build_stream, collect_items};
use crate::AppState;

const COOKIE_NAME: &str = "clipcast_session";
const SESSION_MAX_AGE_SECONDS: u64 = 7 * 24 * 60 * 60;
const MAX_PREVIEW_TEXT_BYTES: u64 = 1024 * 1024;
const MAX_IMAGE_PREVIEW_BYTES: u64 = 80 * 1024 * 1024;

#[derive(Clone)]
pub struct ServerRuntime {
    pub listener: Arc<Mutex<Option<tcp_shutdown::Handle>>>,
    pub sessions: Arc<Mutex<HashMap<String, SessionRecord>>>,
    pub bind_addr: Arc<Mutex<Option<SocketAddr>>>,
    pub auth_throttle: Arc<Mutex<AuthThrottle>>,
}

#[derive(Clone)]
pub struct SessionRecord {
    pub share_id: String,
    pub expires_at: i64,
}

#[cfg(not(target_os = "windows"))]
mod tcp_shutdown {
    pub type Handle = tokio::sync::oneshot::Sender<()>;
}

#[cfg(target_os = "windows")]
mod tcp_shutdown {
    pub type Handle = tokio::sync::oneshot::Sender<()>;
}

impl ServerRuntime {
    pub fn new() -> Self {
        Self {
            listener: Arc::new(Mutex::new(None)),
            sessions: Arc::new(Mutex::new(HashMap::new())),
            bind_addr: Arc::new(Mutex::new(None)),
            auth_throttle: Arc::new(Mutex::new(AuthThrottle::new())),
        }
    }

    pub async fn stop(&self) {
        let mut guard = self.listener.lock().await;
        let was_running = guard.is_some();
        if let Some(handle) = guard.take() {
            let _ = handle.send(());
        }
        *self.bind_addr.lock().await = None;
        self.sessions.lock().await.clear();
        *self.auth_throttle.lock().await = AuthThrottle::new();
        if was_running {
            logging::info("server", "stopped");
        }
    }

    pub async fn start(
        &self,
        app_handle: tauri::AppHandle,
        state: Arc<AppState>,
    ) -> Result<(), String> {
        self.stop().await;
        let config = state.config.lock().await.clone();
        if config.paused {
            return Ok(());
        }
        let ip: IpAddr = if config.bind_ip == "0.0.0.0" || config.bind_ip.is_empty() {
            IpAddr::V4(Ipv4Addr::UNSPECIFIED)
        } else {
            config
                .bind_ip
                .parse()
                .map_err(|_| "监听 IP 格式无效".to_string())?
        };
        let addr = SocketAddr::new(ip, config.port);
        logging::info(
            "server",
            format!("starting bind_ip={} port={}", config.bind_ip, config.port),
        );
        let listener = match tokio::net::TcpListener::bind(addr).await {
            Ok(listener) => listener,
            Err(error) => {
                let message = format!("端口 {} 无法监听：{error}", config.port);
                logging::error("server", &message);
                return Err(message);
            }
        };
        let bound = match listener.local_addr() {
            Ok(bound) => bound,
            Err(error) => {
                let message = format!("无法读取监听地址：{error}");
                logging::error("server", &message);
                return Err(message);
            }
        };
        *self.bind_addr.lock().await = Some(bound);
        logging::info("server", format!("listening address={bound}"));

        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();
        *self.listener.lock().await = Some(shutdown_tx);
        let router = build_router(Arc::new(RouterState {
            app: state,
            app_handle,
            runtime: self.clone(),
        }));
        tokio::spawn(async move {
            let server = axum::serve(listener, router).with_graceful_shutdown(async {
                let _ = shutdown_rx.await;
            });
            if let Err(error) = server.await {
                logging::error("server", format!("axum_server_stopped error={error}"));
            }
        });
        Ok(())
    }
}

#[derive(Clone)]
struct RouterState {
    app: Arc<AppState>,
    app_handle: tauri::AppHandle,
    runtime: ServerRuntime,
}

fn build_router(state: Arc<RouterState>) -> Router {
    Router::new()
        .route("/", get(receiver_index))
        .route("/share/{id}", get(receiver_index))
        .route("/assets/{*path}", get(receiver_asset))
        .route("/default-avatar.png", get(default_avatar_asset))
        .route("/api/share/{id}", get(public_share))
        .route("/api/share/{id}/auth", post(auth_share))
        .route(
            "/api/share/{id}/download/{attachment_id}",
            get(download_attachment),
        )
        .route("/api/share/{id}/media/{attachment_id}", get(stream_media))
        .route("/api/share/{id}/zip/{attachment_id}", get(download_zip))
        .route(
            "/api/share/{id}/browse/{attachment_id}",
            get(browse_directory),
        )
        .route("/api/share/{id}/preview/{attachment_id}", get(preview_file))
        .route("/api/share/{id}/image/{attachment_id}", get(share_image))
        .route("/api/share/{id}/avatar", get(share_avatar))
        .with_state(state)
}

async fn receiver_index() -> Html<&'static str> {
    Html(include_str!("../../dist/index.html"))
}

async fn receiver_asset(
    State(state): State<Arc<RouterState>>,
    AxumPath(path): AxumPath<String>,
) -> Response {
    let clean = path.trim_start_matches('/');
    if clean.contains("..") || clean.contains('\0') {
        return (StatusCode::BAD_REQUEST, "invalid asset").into_response();
    }
    let key = if clean.starts_with("assets/") {
        clean.to_string()
    } else {
        format!("assets/{clean}")
    };
    let asset = state.app_handle.asset_resolver().get(key);
    match asset {
        Some(asset) => {
            let mime = asset.mime_type;
            let mut response = Response::new(Body::from(asset.bytes));
            response.headers_mut().insert(
                CONTENT_TYPE,
                HeaderValue::from_str(&mime)
                    .unwrap_or(HeaderValue::from_static("application/octet-stream")),
            );
            response.headers_mut().insert(
                CACHE_CONTROL,
                HeaderValue::from_static("no-cache, max-age=0"),
            );
            response
        }
        None => (StatusCode::NOT_FOUND, "asset not found").into_response(),
    }
}

async fn default_avatar_asset() -> Response {
    bytes_response(
        include_bytes!("../../public/default-avatar.png").to_vec(),
        "image/png",
        "default-avatar.png",
        false,
    )
}

async fn public_share(
    State(state): State<Arc<RouterState>>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
) -> Response {
    let (share, removed) = {
        let app = &state.app;
        let mut shares = app.shares.lock().await;
        let removed = prune_expired(&mut shares, chrono::Utc::now().timestamp());
        let found = shares.iter().find(|share| share.id == id).cloned();
        (found, removed)
    };
    if !removed.is_empty() {
        crate::storage::remove_share_blobs(&state.app_handle, &removed);
    }
    let Some(share) = share else {
        return (
            StatusCode::NOT_FOUND,
            Json(ErrorBody {
                error: "链接不存在或已过期".to_string(),
            }),
        )
            .into_response();
    };
    let password_required = {
        let config = state.app.config.lock().await;
        config.password_enabled && !config.password_hash.is_empty()
    };
    let access_granted = if password_required {
        session_valid(&state.runtime, &id, &headers).await
    } else {
        true
    };
    let config = state.app.config.lock().await.clone();
    let avatar = if access_granted {
        share
            .sender_avatar
            .clone()
            .or_else(|| avatar_data_url(&state.app_handle))
    } else {
        None
    };
    let public = SharePublic {
        id: share.id,
        kind: share.kind,
        title: share.title,
        created_at: share.created_at,
        expires_at: share.expires_at,
        text: if access_granted { share.text } else { None },
        attachments: if access_granted {
            share.attachments
        } else {
            Vec::new()
        },
        total_size: share.total_size,
        sender_name: if share.sender_name.trim().is_empty() {
            config.nickname
        } else {
            share.sender_name
        },
        sender_signature: if share.sender_signature.trim().is_empty() {
            config.signature
        } else {
            share.sender_signature
        },
        sender_avatar: avatar,
        topbar_style: if share.topbar_style.trim().is_empty() {
            config.topbar_style
        } else {
            share.topbar_style
        },
        password_required,
        access_granted,
        language: config.language,
    };
    Json(public).into_response()
}

async fn auth_share(
    State(state): State<Arc<RouterState>>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<AuthRequest>,
) -> Response {
    let now = Instant::now();
    let blocked_for = state.runtime.auth_throttle.lock().await.blocked_for(now);
    if let Some(wait) = blocked_for {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(AuthResponse {
                ok: false,
                message: Some(format!("Try again in {} seconds", wait.as_secs().max(1))),
            }),
        )
            .into_response();
    }
    {
        let shares = state.app.shares.lock().await;
        let Some(share) = shares.iter().find(|share| share.id == id) else {
            return json_error(StatusCode::NOT_FOUND, "链接不存在或已过期");
        };
        if share.expires_at <= chrono::Utc::now().timestamp() {
            return json_error(StatusCode::GONE, "链接已过期");
        }
    }
    let config = state.app.config.lock().await.clone();
    if !config.password_enabled || config.password_hash.is_empty() {
        return Json(AuthResponse {
            ok: true,
            message: None,
        })
        .into_response();
    }
    let candidate = hash_password(&input.password, &config.password_salt);
    if !constant_time_eq(&candidate, &config.password_hash) {
        state.runtime.auth_throttle.lock().await.record_failure(now);
        return (
            StatusCode::UNAUTHORIZED,
            Json(AuthResponse {
                ok: false,
                message: Some("访问密码不正确".to_string()),
            }),
        )
            .into_response();
    }
    state.runtime.auth_throttle.lock().await.record_success();
    let session = random_token(32);
    let now = chrono::Utc::now().timestamp();
    state.runtime.sessions.lock().await.insert(
        sha256_hex(session.as_bytes()),
        SessionRecord {
            share_id: id,
            expires_at: now + SESSION_MAX_AGE_SECONDS as i64,
        },
    );
    let cookie = format!(
        "{COOKIE_NAME}={session}; Path=/; HttpOnly; SameSite=Lax; Max-Age={SESSION_MAX_AGE_SECONDS}"
    );
    let mut response = Json(AuthResponse {
        ok: true,
        message: None,
    })
    .into_response();
    if let Ok(value) = HeaderValue::from_str(&cookie) {
        response.headers_mut().append(SET_COOKIE, value);
    }
    response
}

async fn session_valid(runtime: &ServerRuntime, share_id: &str, headers: &HeaderMap) -> bool {
    let Some(cookie) = headers.get(COOKIE).and_then(|value| value.to_str().ok()) else {
        return false;
    };
    let session = cookie
        .split(';')
        .find_map(|part| part.trim().strip_prefix(&format!("{COOKIE_NAME}=")));
    let Some(session) = session else {
        return false;
    };
    if session.len() < 32 {
        return false;
    }
    let key = sha256_hex(session.as_bytes());
    let mut sessions = runtime.sessions.lock().await;
    let now = chrono::Utc::now().timestamp();
    sessions.retain(|_, record| record.expires_at > now);
    sessions
        .get(&key)
        .map(|record| record.share_id == share_id)
        .unwrap_or(false)
}

async fn authorized_share(
    state: &Arc<RouterState>,
    id: &str,
    headers: &HeaderMap,
) -> Result<crate::models::ShareRecord, Response> {
    let share = state
        .app
        .shares
        .lock()
        .await
        .iter()
        .find(|share| share.id == id)
        .cloned();
    let Some(share) = share else {
        return Err(json_error(StatusCode::NOT_FOUND, "链接不存在或已过期"));
    };
    if share.expires_at <= chrono::Utc::now().timestamp() {
        return Err(json_error(StatusCode::GONE, "链接已过期"));
    }
    let password_required = {
        let config = state.app.config.lock().await;
        config.password_enabled && !config.password_hash.is_empty()
    };
    if password_required && !session_valid(&state.runtime, id, headers).await {
        return Err(json_error(StatusCode::UNAUTHORIZED, "需要访问密码"));
    }
    Ok(share)
}

async fn download_attachment(
    State(state): State<Arc<RouterState>>,
    AxumPath((id, attachment_id)): AxumPath<(String, String)>,
    Query(query): Query<BrowseQuery>,
    headers: HeaderMap,
) -> Response {
    serve_attachment(state, id, attachment_id, query, headers, false).await
}

async fn stream_media(
    State(state): State<Arc<RouterState>>,
    AxumPath((id, attachment_id)): AxumPath<(String, String)>,
    Query(query): Query<BrowseQuery>,
    headers: HeaderMap,
) -> Response {
    serve_attachment(state, id, attachment_id, query, headers, true).await
}

async fn serve_attachment(
    state: Arc<RouterState>,
    id: String,
    attachment_id: String,
    query: BrowseQuery,
    headers: HeaderMap,
    inline: bool,
) -> Response {
    let share = match authorized_share(&state, &id, &headers).await {
        Ok(share) => share,
        Err(response) => return response,
    };
    let Some(attachment) = share
        .attachments
        .iter()
        .find(|attachment| attachment.id == attachment_id)
    else {
        return json_error(StatusCode::NOT_FOUND, "附件不存在");
    };
    if let Some(inline_data) = &attachment.inline_data {
        return match decode_data_url(inline_data) {
            Ok(bytes) => bytes_response(bytes, &attachment.mime, &attachment.name, !inline),
            Err(error) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, &error),
        };
    }
    let path = match resolve_download_path(attachment.is_dir, &attachment.path, &query.path) {
        Ok(path) => path,
        Err(error) => return json_error(StatusCode::BAD_REQUEST, &error),
    };
    let metadata = match tokio::fs::metadata(&path).await {
        Ok(metadata) if metadata.is_file() => metadata,
        _ => return json_error(StatusCode::NOT_FOUND, "本地文件已不存在"),
    };
    let file = match tokio::fs::File::open(&path).await {
        Ok(file) => file,
        Err(_) => return json_error(StatusCode::NOT_FOUND, "本地文件无法读取"),
    };
    let (name, mime) = if attachment.is_dir {
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("file")
            .to_string();
        let mime = mime_guess::from_path(&path)
            .first_or_octet_stream()
            .to_string();
        (name, mime)
    } else {
        let mime = if attachment.mime.is_empty() || attachment.mime == "application/octet-stream" {
            image_mime(&path)
        } else {
            attachment.mime.clone()
        };
        (attachment.name.clone(), mime)
    };
    stream_file_response(file, metadata.len(), &mime, &name, inline, &headers).await
}

/// Streams a file in fixed-size chunks and supports a single HTTP byte range.
async fn stream_file_response(
    mut file: tokio::fs::File,
    len: u64,
    mime: &str,
    filename: &str,
    inline: bool,
    headers: &HeaderMap,
) -> Response {
    let range = match headers.get(RANGE) {
        Some(value) => match value.to_str() {
            Ok(value) => match parse_range_header(value, len) {
                Ok(range) => range,
                Err(()) => return range_not_satisfiable(len),
            },
            Err(_) => return range_not_satisfiable(len),
        },
        None => None,
    };
    let (start, length, status) = match range {
        Some((start, end)) => (start, end - start + 1, StatusCode::PARTIAL_CONTENT),
        None => (0, len, StatusCode::OK),
    };
    if start > 0 && file.seek(SeekFrom::Start(start)).await.is_err() {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, "无法读取文件范围");
    }
    let stream = async_stream::stream! {
        let mut file = file;
        let mut buffer = vec![0_u8; 64 * 1024];
        let mut remaining = length;
        while remaining > 0 {
            let chunk_len = (remaining as usize).min(buffer.len());
            match file.read(&mut buffer[..chunk_len]).await {
                Ok(0) => break,
                Ok(read) => {
                    remaining = remaining.saturating_sub(read as u64);
                    yield Ok::<Bytes, std::io::Error>(Bytes::copy_from_slice(&buffer[..read]));
                }
                Err(error) => {
                    yield Err(error);
                    break;
                }
            }
        }
    };
    let mut response = Response::new(Body::from_stream(stream));
    *response.status_mut() = status;
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_str(mime).unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    response
        .headers_mut()
        .insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Ok(value) = HeaderValue::from_str(&length.to_string()) {
        response.headers_mut().insert(CONTENT_LENGTH, value);
    }
    if status == StatusCode::PARTIAL_CONTENT {
        if let Ok(value) =
            HeaderValue::from_str(&format!("bytes {}-{}/{}", start, start + length - 1, len))
        {
            response.headers_mut().insert(CONTENT_RANGE, value);
        }
    }
    let disposition = if inline {
        inline_content_disposition(filename)
    } else {
        content_disposition(filename)
    };
    if let Ok(value) = HeaderValue::from_str(&disposition) {
        response.headers_mut().insert(CONTENT_DISPOSITION, value);
    }
    response
}

fn parse_range_header(value: &str, len: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(spec) = value.strip_prefix("bytes=") else {
        return Err(());
    };
    if spec.contains(',') {
        return Ok(None);
    }
    let (start_text, end_text) = spec.split_once('-').ok_or(())?;
    if len == 0 {
        return Err(());
    }
    if start_text.is_empty() {
        let suffix = end_text.parse::<u64>().map_err(|_| ())?;
        if suffix == 0 {
            return Err(());
        }
        return Ok(Some((len.saturating_sub(suffix), len - 1)));
    }
    let start = start_text.parse::<u64>().map_err(|_| ())?;
    if start >= len {
        return Err(());
    }
    let end = if end_text.is_empty() {
        len - 1
    } else {
        end_text.parse::<u64>().map_err(|_| ())?.min(len - 1)
    };
    if end < start {
        return Err(());
    }
    Ok(Some((start, end)))
}

fn range_not_satisfiable(len: u64) -> Response {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
    response
        .headers_mut()
        .insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Ok(value) = HeaderValue::from_str(&format!("bytes */{len}")) {
        response.headers_mut().insert(CONTENT_RANGE, value);
    }
    response
}

async fn download_zip(
    State(state): State<Arc<RouterState>>,
    AxumPath((id, attachment_id)): AxumPath<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let share = match authorized_share(&state, &id, &headers).await {
        Ok(share) => share,
        Err(response) => return response,
    };
    let Some(attachment) = share
        .attachments
        .iter()
        .find(|attachment| attachment.id == attachment_id)
    else {
        return json_error(StatusCode::NOT_FOUND, "附件不存在");
    };
    let root = Path::new(&attachment.path);
    let items = if attachment.is_dir {
        collect_items(root, "", true)
    } else {
        match resolve_download_path(false, &attachment.path, "") {
            Ok(path) if path.is_file() => Ok(vec![crate::zip_stream::ZipItem {
                source: path,
                archive_name: attachment.name.clone(),
                is_dir: false,
            }]),
            Ok(_) => return json_error(StatusCode::NOT_FOUND, "本地文件已不存在"),
            Err(error) => Err(error),
        }
    };
    let items = match items {
        Ok(items) => items,
        Err(error) => return json_error(StatusCode::BAD_REQUEST, &error),
    };
    let stream = build_stream(items);
    let filename = if attachment.is_dir {
        format!("{}.zip", attachment.name)
    } else {
        format!(
            "{}.zip",
            attachment
                .name
                .trim_end_matches(|ch| ch == '.' || ch == '/')
        )
    };
    let mut response = Response::new(Body::from_stream(stream));
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/zip"));
    if let Ok(value) = HeaderValue::from_str(&content_disposition(&filename)) {
        response.headers_mut().insert(CONTENT_DISPOSITION, value);
    }
    response
}

async fn browse_directory(
    State(state): State<Arc<RouterState>>,
    AxumPath((id, attachment_id)): AxumPath<(String, String)>,
    Query(query): Query<BrowseQuery>,
    headers: HeaderMap,
) -> Response {
    let share = match authorized_share(&state, &id, &headers).await {
        Ok(share) => share,
        Err(response) => return response,
    };
    let Some(attachment) = share
        .attachments
        .iter()
        .find(|item| item.id == attachment_id)
    else {
        return json_error(StatusCode::NOT_FOUND, "附件不存在");
    };
    if !attachment.is_dir {
        return json_error(StatusCode::BAD_REQUEST, "附件不是文件夹");
    }
    let root = Path::new(&attachment.path);
    let rel = query.path;
    match list_directory(root, &rel) {
        Ok(items) => {
            let nodes = items
                .into_iter()
                .map(|(name, rel_path, size, is_dir)| {
                    let full = root.join(&rel_path);
                    BrowserNode {
                        name,
                        preview_kind: if is_dir {
                            "directory".to_string()
                        } else {
                            preview_kind(&full).to_string()
                        },
                        rel_path,
                        size,
                        is_dir,
                    }
                })
                .collect::<Vec<_>>();
            Json(nodes).into_response()
        }
        Err(error) => json_error(StatusCode::BAD_REQUEST, &error),
    }
}

async fn preview_file(
    State(state): State<Arc<RouterState>>,
    AxumPath((id, attachment_id)): AxumPath<(String, String)>,
    Query(query): Query<BrowseQuery>,
    headers: HeaderMap,
) -> Response {
    let share = match authorized_share(&state, &id, &headers).await {
        Ok(share) => share,
        Err(response) => return response,
    };
    let Some(attachment) = share
        .attachments
        .iter()
        .find(|item| item.id == attachment_id)
    else {
        return json_error(StatusCode::NOT_FOUND, "附件不存在");
    };
    let rel = query.path;
    let target = if attachment.is_dir {
        match resolve_in_root(Path::new(&attachment.path), &rel) {
            Ok(path) => path,
            Err(error) => return json_error(StatusCode::BAD_REQUEST, &error),
        }
    } else {
        PathBuf::from(&attachment.path)
    };
    if !is_previewable_text(&target) {
        return json_error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "该文件不支持文字预览");
    }
    let metadata = match tokio::fs::metadata(&target).await {
        Ok(metadata) => metadata,
        Err(_) => return json_error(StatusCode::NOT_FOUND, "文件不存在"),
    };
    if metadata.len() > MAX_PREVIEW_TEXT_BYTES {
        return json_error(StatusCode::PAYLOAD_TOO_LARGE, "文件过大，无法预览");
    }
    match tokio::fs::read_to_string(&target).await {
        Ok(text) => Json(serde_json::json!({ "name": target.file_name().and_then(|v| v.to_str()).unwrap_or("file"), "text": text })).into_response(),
        Err(_) => json_error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "文件不是可读文本"),
    }
}

async fn share_image(
    State(state): State<Arc<RouterState>>,
    AxumPath((id, attachment_id)): AxumPath<(String, String)>,
    Query(query): Query<BrowseQuery>,
    headers: HeaderMap,
) -> Response {
    let share = match authorized_share(&state, &id, &headers).await {
        Ok(share) => share,
        Err(response) => return response,
    };
    let Some(attachment) = share
        .attachments
        .iter()
        .find(|item| item.id == attachment_id)
    else {
        return json_error(StatusCode::NOT_FOUND, "附件不存在");
    };
    if let Some(inline) = &attachment.inline_data {
        return match decode_data_url(inline) {
            Ok(bytes) => bytes_response(bytes, "image/png", &attachment.name, false),
            Err(error) => json_error(StatusCode::INTERNAL_SERVER_ERROR, &error),
        };
    }
    let rel = query.path;
    let target = if attachment.is_dir {
        match resolve_in_root(Path::new(&attachment.path), &rel) {
            Ok(path) => path,
            Err(error) => return json_error(StatusCode::BAD_REQUEST, &error),
        }
    } else {
        PathBuf::from(&attachment.path)
    };
    if !is_previewable_image(&target) {
        return json_error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "该文件不支持图片预览");
    }
    let metadata = match tokio::fs::metadata(&target).await {
        Ok(metadata) => metadata,
        Err(_) => return json_error(StatusCode::NOT_FOUND, "文件不存在"),
    };
    if metadata.len() > MAX_IMAGE_PREVIEW_BYTES {
        return json_error(StatusCode::PAYLOAD_TOO_LARGE, "图片过大，无法预览");
    }
    let file = match tokio::fs::File::open(&target).await {
        Ok(file) => file,
        Err(_) => return json_error(StatusCode::NOT_FOUND, "图片无法读取"),
    };
    stream_file_response(
        file,
        metadata.len(),
        &image_mime(&target),
        &attachment.name,
        true,
        &headers,
    )
    .await
}

async fn share_avatar(
    State(state): State<Arc<RouterState>>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
) -> Response {
    let share = match authorized_share(&state, &id, &headers).await {
        Ok(share) => share,
        Err(response) => return response,
    };
    if let Some(url) = share
        .sender_avatar
        .and_then(|value| decode_data_url(&value).ok())
    {
        return bytes_response(url, "image/png", "avatar.png", false);
    }
    if let Some(bytes) =
        avatar_data_url(&state.app_handle).and_then(|value| decode_data_url(&value).ok())
    {
        return bytes_response(bytes, "image/png", "avatar.png", false);
    }
    let fallback = include_bytes!("../../public/default-avatar.png").to_vec();
    bytes_response(fallback, "image/png", "avatar.png", false)
}

fn bytes_response(bytes: Vec<u8>, mime: &str, filename: &str, attachment: bool) -> Response {
    let mut response = Response::new(Body::from(Bytes::from(bytes)));
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_str(mime).unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    if attachment {
        if let Ok(value) = HeaderValue::from_str(&content_disposition(filename)) {
            response.headers_mut().insert(CONTENT_DISPOSITION, value);
        }
    }
    response
}

fn content_disposition(filename: &str) -> String {
    let safe = safe_header_value(filename);
    let encoded =
        percent_encoding::utf8_percent_encode(filename, percent_encoding::NON_ALPHANUMERIC);
    format!(
        "attachment; filename=\"{}\"; filename*=UTF-8''{}",
        safe, encoded
    )
}

fn inline_content_disposition(filename: &str) -> String {
    let safe = safe_header_value(filename);
    let encoded =
        percent_encoding::utf8_percent_encode(filename, percent_encoding::NON_ALPHANUMERIC);
    format!(
        "inline; filename=\"{}\"; filename*=UTF-8''{}",
        safe, encoded
    )
}

fn json_error(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(ErrorBody {
            error: message.to_string(),
        }),
    )
        .into_response()
}

async fn cleanup_expired(state: &Arc<AppState>, app_handle: &tauri::AppHandle) {
    let mut shares = state.shares.lock().await;
    let removed = prune_expired(&mut shares, chrono::Utc::now().timestamp());
    if !removed.is_empty() {
        logging::info("shares", format!("expired_cleanup count={}", removed.len()));
        let snapshot = {
            let config = state.config.lock().await.clone();
            crate::models::StoredState {
                config,
                shares: shares.clone(),
            }
        };
        drop(shares);
        crate::storage::remove_share_blobs(app_handle, &removed);
        let _ = save_state(app_handle, &snapshot);
    }
}

pub async fn start_background_maintenance(state: Arc<AppState>, app_handle: tauri::AppHandle) {
    loop {
        cleanup_expired(&state, &app_handle).await;
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
}

#[derive(Deserialize)]
struct BrowseQuery {
    #[serde(default)]
    path: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_range_supports_standard_single_ranges() {
        assert_eq!(
            parse_range_header("bytes=0-1023", 10_000),
            Ok(Some((0, 1023)))
        );
        assert_eq!(
            parse_range_header("bytes=9000-", 10_000),
            Ok(Some((9000, 9999)))
        );
        assert_eq!(
            parse_range_header("bytes=-200", 10_000),
            Ok(Some((9800, 9999)))
        );
        assert_eq!(
            parse_range_header("bytes=500-2000", 10_000),
            Ok(Some((500, 2000)))
        );
        assert_eq!(
            parse_range_header("bytes=0-99999", 10_000),
            Ok(Some((0, 9999)))
        );
    }

    #[test]
    fn parse_range_rejects_invalid_ranges() {
        assert_eq!(parse_range_header("bytes=10000-", 10_000), Err(()));
        assert_eq!(parse_range_header("bytes=20-10", 10_000), Err(()));
        assert_eq!(parse_range_header("bytes=0-0", 0), Err(()));
        assert_eq!(parse_range_header("items=0-1", 10), Err(()));
        assert_eq!(parse_range_header("bytes=0-1,4-5", 10), Ok(None));
    }
}
