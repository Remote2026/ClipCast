use serde::{Deserialize, Serialize};

fn default_language() -> String {
    "en".to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub port: u16,
    pub bind_ip: String,
    pub password_enabled: bool,
    pub password_hash: String,
    pub password_salt: String,
    pub expiry_days: u32,
    pub topbar_style: String,
    pub nickname: String,
    pub signature: String,
    pub avatar_path: Option<String>,
    pub autostart: bool,
    pub paused: bool,
    #[serde(default = "default_language")]
    pub language: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            port: 48620,
            bind_ip: "0.0.0.0".to_string(),
            password_enabled: false,
            password_hash: String::new(),
            password_salt: String::new(),
            expiry_days: 3,
            topbar_style: "mint".to_string(),
            nickname: "Peter".to_string(),
            signature: String::new(),
            avatar_path: None,
            autostart: true,
            paused: false,
            language: default_language(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkInterface {
    pub name: String,
    pub ip: String,
    pub is_virtual: bool,
    pub recommended: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    pub running: bool,
    pub bind_ip: String,
    pub port: u16,
    pub url: Option<String>,
    pub last_error: Option<String>,
    pub active_links: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: String,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
    pub is_image: bool,
    pub mime: String,
    #[serde(default)]
    pub inline_data: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareRecord {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub text: Option<String>,
    pub attachments: Vec<Attachment>,
    pub total_size: u64,
    pub sender_name: String,
    pub sender_signature: String,
    pub sender_avatar: Option<String>,
    pub topbar_style: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareSummary {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub total_size: u64,
    pub item_count: usize,
    pub url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredState {
    pub config: AppConfig,
    pub shares: Vec<ShareRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingItem {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
    pub is_image: bool,
    pub mime: String,
    #[serde(default)]
    pub inline_data: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingShare {
    pub token: String,
    pub kind: String,
    pub title: String,
    pub text: Option<String>,
    pub items: Vec<PendingItem>,
    pub total_size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserNode {
    pub name: String,
    pub rel_path: String,
    pub size: u64,
    pub is_dir: bool,
    pub preview_kind: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthRequest {
    pub password: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthResponse {
    pub ok: bool,
    pub message: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharePublic {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub text: Option<String>,
    pub attachments: Vec<Attachment>,
    pub total_size: u64,
    pub sender_name: String,
    pub sender_signature: String,
    pub sender_avatar: Option<String>,
    pub topbar_style: String,
    pub password_required: bool,
    pub access_granted: bool,
    pub language: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorBody {
    pub error: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveConfigInput {
    pub port: u16,
    pub bind_ip: String,
    pub password_enabled: bool,
    #[serde(default)]
    pub password: Option<String>,
    pub expiry_days: u32,
    pub topbar_style: String,
    pub nickname: String,
    pub signature: String,
    pub autostart: bool,
    pub paused: bool,
    #[serde(default = "default_language")]
    pub language: String,
}
