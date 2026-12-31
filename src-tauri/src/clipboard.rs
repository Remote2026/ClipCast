use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use clipboard_rs::{
    common::RustImage, Clipboard, ClipboardContext, ClipboardHandler, ClipboardWatcher,
    ClipboardWatcherContext, RustImageData, WatcherShutdown,
};
use serde::Serialize;
use tokio::sync::mpsc;

use crate::logging;
use crate::models::{PendingItem, PendingShare};
use crate::security::random_token;
use crate::storage::image_mime;

const TEXT_DOUBLE_COPY_WINDOW: Duration = Duration::from_millis(600);
const SAME_SNAPSHOT_DEDUP_WINDOW: Duration = Duration::from_millis(400);
const CLIPBOARD_READ_ATTEMPTS: usize = 3;
const CLIPBOARD_READ_RETRY_DELAY: Duration = Duration::from_millis(40);
const WATCH_INTERVAL: Duration = Duration::from_millis(100);
const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;
const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClipboardKind {
    Files,
    Image,
    Text,
    Ignored,
}

impl ClipboardKind {
    fn label(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::Image => "image",
            Self::Text => "text",
            Self::Ignored => "ignored",
        }
    }
}

#[derive(Clone, Debug)]
struct Snapshot {
    kind: ClipboardKind,
    fingerprint: u64,
    text: Option<String>,
    files: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardEvent {
    pub kind: String,
    pub reason: String,
}

pub struct ClipboardService {
    pending: Arc<StdMutex<Option<PendingShare>>>,
    pending_dir: Option<PathBuf>,
    event_tx: mpsc::UnboundedSender<ClipboardEvent>,
    shutdown: StdMutex<Option<WatcherShutdown>>,
    paused: Arc<AtomicBool>,
    own_writes: Arc<StdMutex<Vec<(String, Instant)>>>,
}

fn lock_unpoisoned<T>(mutex: &StdMutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl ClipboardService {
    pub fn new(event_tx: mpsc::UnboundedSender<ClipboardEvent>, pending_dir: Option<PathBuf>) -> Self {
        Self {
            pending: Arc::new(StdMutex::new(None)),
            pending_dir,
            event_tx,
            shutdown: StdMutex::new(None),
            paused: Arc::new(AtomicBool::new(false)),
            own_writes: Arc::new(StdMutex::new(Vec::new())),
        }
    }

    pub fn start(&self) -> Result<(), String> {
        let mut guard = lock_unpoisoned(&self.shutdown);
        if guard.is_some() {
            return Ok(());
        }
        let pending = self.pending.clone();
        let pending_dir = self.pending_dir.clone();
        let event_tx = self.event_tx.clone();
        let paused = self.paused.clone();
        let own_writes = self.own_writes.clone();

        let mut watcher = match ClipboardWatcherContext::new_with_interval(WATCH_INTERVAL) {
            Ok(watcher) => watcher,
            Err(error) => {
                let message = format!("无法启动剪贴板监听：{error}");
                logging::error("clipboard", &message);
                return Err(message);
            }
        };
        let handler = match ClipcastClipboardHandler::new(pending, pending_dir, event_tx, paused, own_writes) {
            Ok(handler) => handler,
            Err(error) => {
                logging::error("clipboard", &error);
                return Err(error);
            }
        };
        let shutdown = watcher.add_handler(handler).get_shutdown_channel();

        std::thread::Builder::new()
            .name("clipcast-clipboard".to_string())
            .spawn(move || {
                logging::info("clipboard", "watcher_thread_started");
                watcher.start_watch();
                logging::info("clipboard", "watcher_thread_stopped");
            })
            .map_err(|error| {
                let message = format!("无法创建剪贴板线程：{error}");
                logging::error("clipboard", &message);
                message
            })?;
        *guard = Some(shutdown);
        logging::info(
            "clipboard",
            format!("watcher_started interval_ms={}", WATCH_INTERVAL.as_millis()),
        );
        Ok(())
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    pub fn get_pending(&self) -> Option<PendingShare> {
        lock_unpoisoned(&self.pending).clone()
    }

    /// Takes the pending share without deleting its temporary payload files
    /// (used when the share is about to be created).
    pub fn take_pending(&self) -> Option<PendingShare> {
        lock_unpoisoned(&self.pending).take()
    }

    /// Discards the pending share and removes any temporary payload files.
    pub fn discard_pending(&self) -> Option<PendingShare> {
        let taken = lock_unpoisoned(&self.pending).take();
        if let Some(pending) = &taken {
            remove_pending_files(&self.pending_dir, pending);
        }
        taken
    }

    pub fn mark_own_write(&self, value: &str) {
        let mut guard = lock_unpoisoned(&self.own_writes);
        let now = Instant::now();
        prune_and_check_own_write(&mut guard, value, now);
        guard.push((value.to_string(), now));
    }
}

struct ClipcastClipboardHandler {
    ctx: ClipboardContext,
    pending: Arc<StdMutex<Option<PendingShare>>>,
    pending_dir: Option<PathBuf>,
    event_tx: mpsc::UnboundedSender<ClipboardEvent>,
    paused: Arc<AtomicBool>,
    own_writes: Arc<StdMutex<Vec<(String, Instant)>>>,
    last_snapshot: Option<Snapshot>,
    last_snapshot_at: Option<Instant>,
    last_text_event: Option<(u64, Instant)>,
}

impl ClipcastClipboardHandler {
    fn new(
        pending: Arc<StdMutex<Option<PendingShare>>>,
        pending_dir: Option<PathBuf>,
        event_tx: mpsc::UnboundedSender<ClipboardEvent>,
        paused: Arc<AtomicBool>,
        own_writes: Arc<StdMutex<Vec<(String, Instant)>>>,
    ) -> Result<Self, String> {
        Ok(Self {
            ctx: ClipboardContext::new()
                .map_err(|error| format!("无法初始化剪贴板读取：{error}"))?,
            pending,
            pending_dir,
            event_tx,
            paused,
            own_writes,
            last_snapshot: None,
            last_snapshot_at: None,
            last_text_event: None,
        })
    }

    fn is_own_write(&mut self, value: &str) -> bool {
        let mut guard = lock_unpoisoned(&self.own_writes);
        prune_and_check_own_write(&mut guard, value, Instant::now())
    }

    fn take_snapshot(&mut self) -> Snapshot {
        if self.is_privacy_marked() {
            logging::info("clipboard", "ignored reason=privacy-marked");
            return ignored_snapshot();
        }

        if self.ctx.has(clipboard_rs::ContentFormat::Files) {
            let ctx = &self.ctx;
            let files = retry_read(
                "files",
                CLIPBOARD_READ_ATTEMPTS,
                CLIPBOARD_READ_RETRY_DELAY,
                || {
                    let files = ctx.get_files().map_err(|error| error.to_string())?;
                    if files.is_empty() {
                        Err("empty file list".to_string())
                    } else {
                        Ok(files)
                    }
                },
            );
            match files {
                Ok(files) => {
                    let fingerprint = fingerprint_strings(&files);
                    return Snapshot {
                        kind: ClipboardKind::Files,
                        fingerprint,
                        text: None,
                        files,
                    };
                }
                Err(error) => {
                    logging::warn(
                        "clipboard",
                        format!(
                            "ignored reason=file-read-failed attempts={CLIPBOARD_READ_ATTEMPTS} error={error}"
                        ),
                    );
                    return ignored_snapshot();
                }
            }
        }

        if self.ctx.has(clipboard_rs::ContentFormat::Image) {
            if let Ok(image) = self.ctx.get_image() {
                let fingerprint = fingerprint_image(&image);
                return Snapshot {
                    kind: ClipboardKind::Image,
                    fingerprint,
                    text: None,
                    files: Vec::new(),
                };
            } else {
                logging::warn("clipboard", "image-read-failed");
            }
        }

        if self.ctx.has(clipboard_rs::ContentFormat::Text) {
            if let Ok(text) = self.ctx.get_text() {
                if !text.is_empty() {
                    let fingerprint = fingerprint_string(&text);
                    return Snapshot {
                        kind: ClipboardKind::Text,
                        fingerprint,
                        text: Some(text),
                        files: Vec::new(),
                    };
                }
            } else {
                logging::warn("clipboard", "text-read-failed");
            }
        }

        logging::info("clipboard", "ignored reason=empty-or-unsupported");
        ignored_snapshot()
    }

    #[cfg(target_os = "windows")]
    fn is_privacy_marked(&self) -> bool {
        use clipboard_win::raw::{is_format_avail, register_format};
        if let Some(format) = register_format("ExcludeClipboardContentFromMonitorProcessing") {
            if is_format_avail(format.get()) {
                return true;
            }
        }
        false
    }

    #[cfg(target_os = "macos")]
    fn is_privacy_marked(&self) -> bool {
        use objc2::rc::autoreleasepool;
        use objc2_app_kit::NSPasteboard;
        autoreleasepool(|_| {
            let pasteboard = NSPasteboard::generalPasteboard();
            let Some(types) = pasteboard.types() else {
                return false;
            };
            let hidden = [
                "org.nspasteboard.ConcealedType",
                "org.nspasteboard.TransientType",
                "org.nspasteboard.AutoGeneratedType",
                "com.agilebits.onepassword",
            ];
            for item in types.iter() {
                let name = item.to_string();
                if hidden.iter().any(|prefix| name.starts_with(prefix)) {
                    return true;
                }
            }
            false
        })
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    fn is_privacy_marked(&self) -> bool {
        false
    }

    fn set_pending(&self, pending: Option<PendingShare>) {
        let old = {
            let mut guard = lock_unpoisoned(&self.pending);
            std::mem::replace(&mut *guard, pending)
        };
        if let Some(old) = old {
            remove_pending_files(&self.pending_dir, &old);
        }
    }

    fn emit(&self, event: ClipboardEvent) {
        let _ = self.event_tx.send(event);
    }

    fn handle_files(&mut self, snapshot: Snapshot) {
        let items = snapshot
            .files
            .iter()
            .filter_map(|path| pending_item_from_path(Path::new(path)))
            .collect::<Vec<_>>();
        if items.is_empty() {
            logging::warn(
                "clipboard",
                format!(
                    "ignored reason=file-metadata-missing file_count={}",
                    snapshot.files.len()
                ),
            );
            return;
        }
        let total_size = items.iter().map(|item| item.size).sum();
        let item_count = items.len();
        let first_name = items
            .first()
            .map(|item| item.name.clone())
            .unwrap_or_default();
        // Multi-file titles are localized by the UI from kind + item count.
        let title = if items.len() == 1 {
            items[0].name.clone()
        } else {
            String::new()
        };
        self.set_pending(Some(PendingShare {
            token: random_token(16),
            kind: "files".to_string(),
            title,
            text: None,
            items,
            total_size,
        }));
        logging::info(
            "clipboard",
            format!(
                "pending_created kind=files count={} first={} total_bytes={}",
                item_count, first_name, total_size
            ),
        );
        self.emit(ClipboardEvent {
            kind: "files".to_string(),
            reason: "file-copy".to_string(),
        });
    }

    fn handle_image(&mut self) {
        let image = match self.ctx.get_image() {
            Ok(image) => image,
            Err(error) => {
                logging::error("clipboard", format!("image-read-failed error={error}"));
                return;
            }
        };
        // Small preview for the popup only; the full PNG is stored on disk so the
        // base64 payload never travels through the pending state or IPC.
        let thumbnail = image
            .thumbnail(96, 96)
            .ok()
            .and_then(|thumb| thumb.to_png().ok())
            .map(|png| {
                use base64::Engine;
                format!(
                    "data:image/png;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(png.get_bytes())
                )
            });
        let png = match image.to_png() {
            Ok(png) => png,
            Err(error) => {
                logging::error("clipboard", format!("image-encode-failed error={error}"));
                return;
            }
        };
        let bytes = png.get_bytes();
        if bytes.len() > MAX_IMAGE_BYTES {
            logging::warn(
                "clipboard",
                format!(
                    "ignored reason=image-too-large bytes={} max_bytes={MAX_IMAGE_BYTES}",
                    bytes.len()
                ),
            );
            return;
        }
        let token = random_token(16);
        let pending_path = self.pending_dir.as_ref().and_then(|dir| {
            let path = dir.join(format!("{token}.png"));
            match std::fs::write(&path, bytes) {
                Ok(()) => Some(path),
                Err(error) => {
                    logging::warn(
                        "clipboard",
                        format!("pending_image_write_failed error={error}"),
                    );
                    None
                }
            }
        });
        let (path, inline_data) = match pending_path {
            Some(path) => (path.to_string_lossy().to_string(), thumbnail),
            None => {
                use base64::Engine;
                let data = format!(
                    "data:image/png;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(bytes)
                );
                (String::new(), Some(data))
            }
        };
        let item = PendingItem {
            name: format!(
                "clipboard-{}.png",
                chrono::Local::now().format("%Y%m%d-%H%M%S")
            ),
            path,
            size: bytes.len() as u64,
            is_dir: false,
            is_image: true,
            mime: "image/png".to_string(),
            inline_data,
        };
        self.set_pending(Some(PendingShare {
            token,
            kind: "image".to_string(),
            title: String::new(),
            text: None,
            total_size: item.size,
            items: vec![item],
        }));
        logging::info(
            "clipboard",
            format!("pending_created kind=image bytes={}", bytes.len()),
        );
        self.emit(ClipboardEvent {
            kind: "image".to_string(),
            reason: "bitmap-copy".to_string(),
        });
    }

    fn handle_text(&mut self, snapshot: Snapshot, now: Instant) {
        let Some(text) = snapshot.text else {
            return;
        };
        if text.len() > MAX_TEXT_BYTES {
            self.last_text_event = None;
            logging::warn(
                "clipboard",
                format!(
                    "ignored reason=text-too-large bytes={} max_bytes={MAX_TEXT_BYTES}",
                    text.len()
                ),
            );
            return;
        }
        if self.is_own_write(&text) {
            self.last_text_event = None;
            logging::info("clipboard", "ignored reason=own-write");
            return;
        }
        let is_second = self
            .last_text_event
            .as_ref()
            .map(|(fingerprint, at)| {
                *fingerprint == snapshot.fingerprint
                    && now.duration_since(*at) <= TEXT_DOUBLE_COPY_WINDOW
            })
            .unwrap_or(false);
        self.last_text_event = Some((snapshot.fingerprint, now));
        if !is_second {
            logging::info(
                "clipboard",
                format!(
                    "text_first_copy bytes={} window_ms={}",
                    text.len(),
                    TEXT_DOUBLE_COPY_WINDOW.as_millis()
                ),
            );
            return;
        }
        self.last_text_event = None;
        let item = PendingItem {
            name: if looks_like_code(&text) {
                "shared-snippet.txt".to_string()
            } else {
                "shared-text.txt".to_string()
            },
            path: String::new(),
            size: text.len() as u64,
            is_dir: false,
            is_image: false,
            mime: "text/plain".to_string(),
            inline_data: None,
        };
        let text_len = text.len();
        self.set_pending(Some(PendingShare {
            token: random_token(16),
            kind: "text".to_string(),
            title: String::new(),
            text: Some(text),
            items: Vec::new(),
            total_size: item.size,
        }));
        logging::info(
            "clipboard",
            format!("pending_created kind=text bytes={text_len}"),
        );
        self.emit(ClipboardEvent {
            kind: "text".to_string(),
            reason: "double-copy".to_string(),
        });
    }
}

impl ClipboardHandler for ClipcastClipboardHandler {
    fn on_clipboard_change(&mut self) {
        if self.paused.load(Ordering::Relaxed) {
            logging::info("clipboard", "ignored reason=paused");
            return;
        }
        let now = Instant::now();
        let snapshot = self.take_snapshot();
        if snapshot.kind == ClipboardKind::Ignored {
            return;
        }
        if snapshot.kind != ClipboardKind::Text
            && is_recent_same_snapshot(
                self.last_snapshot.as_ref(),
                self.last_snapshot_at,
                &snapshot,
                now,
            )
        {
            logging::info(
                "clipboard",
                format!(
                    "ignored reason=duplicate-within-window kind={} window_ms={}",
                    snapshot.kind.label(),
                    SAME_SNAPSHOT_DEDUP_WINDOW.as_millis()
                ),
            );
            return;
        }
        // Store a stripped snapshot for dedup (only kind + fingerprint are read
        // back); payload text/files move into the handlers to avoid clones.
        self.last_snapshot = Some(Snapshot {
            kind: snapshot.kind,
            fingerprint: snapshot.fingerprint,
            text: None,
            files: Vec::new(),
        });
        self.last_snapshot_at = Some(now);
        match snapshot.kind {
            ClipboardKind::Files => self.handle_files(snapshot),
            ClipboardKind::Image => self.handle_image(),
            ClipboardKind::Text => self.handle_text(snapshot, now),
            ClipboardKind::Ignored => {}
        }
    }
}

fn ignored_snapshot() -> Snapshot {
    Snapshot {
        kind: ClipboardKind::Ignored,
        fingerprint: 0,
        text: None,
        files: Vec::new(),
    }
}

fn retry_read<T, F>(label: &str, attempts: usize, delay: Duration, mut read: F) -> Result<T, String>
where
    F: FnMut() -> Result<T, String>,
{
    let attempts = attempts.max(1);
    let mut last_error = String::from("unknown clipboard read error");
    for attempt in 1..=attempts {
        match read() {
            Ok(value) => {
                if attempt > 1 {
                    logging::info(
                        "clipboard",
                        format!("read_recovered kind={label} attempt={attempt}/{attempts}"),
                    );
                }
                return Ok(value);
            }
            Err(error) => {
                last_error = error;
                logging::warn(
                    "clipboard",
                    format!(
                        "read_attempt_failed kind={label} attempt={attempt}/{attempts} error={last_error}"
                    ),
                );
                if attempt < attempts && !delay.is_zero() {
                    std::thread::sleep(delay);
                }
            }
        }
    }
    Err(last_error)
}

fn is_recent_same_snapshot(
    last: Option<&Snapshot>,
    last_at: Option<Instant>,
    current: &Snapshot,
    now: Instant,
) -> bool {
    let (Some(last), Some(last_at)) = (last, last_at) else {
        return false;
    };
    if last.kind != current.kind || last.fingerprint != current.fingerprint {
        return false;
    }
    now.checked_duration_since(last_at)
        .map(|age| age < SAME_SNAPSHOT_DEDUP_WINDOW)
        .unwrap_or(false)
}

fn pending_item_from_path(path: &Path) -> Option<PendingItem> {
    let metadata = std::fs::metadata(path).ok()?;
    let is_dir = metadata.is_dir();
    let mime = if is_dir {
        "inode/directory".to_string()
    } else {
        image_mime(path)
    };
    Some(PendingItem {
        name: path.file_name()?.to_string_lossy().to_string(),
        path: path.to_string_lossy().to_string(),
        size: if is_dir {
            directory_size_fast(path).unwrap_or(0)
        } else {
            metadata.len()
        },
        is_dir,
        is_image: !is_dir && mime.starts_with("image/"),
        mime,
        inline_data: None,
    })
}

fn directory_size_fast(root: &Path) -> Option<u64> {
    let mut total = 0_u64;
    let mut count = 0_u64;
    let walker = walkdir::WalkDir::new(root)
        .max_depth(4)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok);
    for entry in walker {
        if count > 5000 {
            return None;
        }
        count += 1;
        if entry.file_type().is_file() {
            total = total.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
        }
    }
    Some(total)
}

fn looks_like_code(text: &str) -> bool {
    let signals = [
        "fn ",
        "const ",
        "let ",
        "function ",
        "class ",
        "import ",
        "def ",
        "SELECT ",
        "=>",
        "});",
        "</",
        "#include",
        "Console.",
        "return ",
    ];
    signals.iter().any(|signal| text.contains(signal))
}

fn fingerprint_string(value: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn fingerprint_strings(values: &[String]) -> u64 {
    let mut hasher = DefaultHasher::new();
    values.hash(&mut hasher);
    hasher.finish()
}

fn fingerprint_image(image: &RustImageData) -> u64 {
    let mut hasher = DefaultHasher::new();
    let (width, height) = image.get_size();
    width.hash(&mut hasher);
    height.hash(&mut hasher);
    // Hash a small thumbnail instead of re-encoding the full-resolution image.
    if let Ok(thumb) = image.thumbnail(32, 32) {
        if let Ok(png) = thumb.to_png() {
            png.get_bytes().hash(&mut hasher);
        }
    }
    hasher.finish()
}

fn remove_pending_files(pending_dir: &Option<PathBuf>, pending: &PendingShare) {
    let Some(dir) = pending_dir else {
        return;
    };
    for item in &pending.items {
        if item.path.is_empty() {
            continue;
        }
        let path = Path::new(&item.path);
        if path.parent() == Some(dir.as_path()) {
            let _ = std::fs::remove_file(path);
        }
    }
}

const OWN_WRITE_TTL: Duration = Duration::from_secs(5);

fn prune_and_check_own_write(
    entries: &mut Vec<(String, Instant)>,
    value: &str,
    now: Instant,
) -> bool {
    entries.retain(|(_, written_at)| {
        now.checked_duration_since(*written_at)
            .map(|age| age < OWN_WRITE_TTL)
            .unwrap_or(false)
    });
    entries.iter().any(|(written, _)| written == value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn own_write_entries_match_within_ttl_and_expire_after() {
        let now = Instant::now();
        let mut entries = vec![("http://host/share/abc".to_string(), now)];
        let link = "http://host/share/abc";
        assert!(prune_and_check_own_write(
            &mut entries,
            link,
            now + Duration::from_secs(1)
        ));
        assert!(!prune_and_check_own_write(
            &mut entries,
            "http://host/share/other",
            now + Duration::from_secs(1)
        ));
        assert!(!prune_and_check_own_write(
            &mut entries,
            link,
            now + Duration::from_secs(6)
        ));
        assert!(entries.is_empty());
    }

    #[test]
    fn remove_pending_files_deletes_only_files_inside_pending_dir() {
        let dir = std::env::temp_dir().join(format!(
            "clipcast-pending-files-{}",
            crate::security::random_token(6)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let inside = dir.join("token.png");
        std::fs::write(&inside, b"png").unwrap();
        let outside = std::env::temp_dir().join(format!(
            "clipcast-outside-{}.txt",
            crate::security::random_token(6)
        ));
        std::fs::write(&outside, b"keep").unwrap();
        let pending = PendingShare {
            token: "t".to_string(),
            kind: "image".to_string(),
            title: String::new(),
            text: None,
            items: vec![
                PendingItem {
                    name: "a.png".to_string(),
                    path: inside.to_string_lossy().to_string(),
                    size: 3,
                    is_dir: false,
                    is_image: true,
                    mime: "image/png".to_string(),
                    inline_data: None,
                },
                PendingItem {
                    name: "b.txt".to_string(),
                    path: outside.to_string_lossy().to_string(),
                    size: 4,
                    is_dir: false,
                    is_image: false,
                    mime: "text/plain".to_string(),
                    inline_data: None,
                },
            ],
            total_size: 7,
        };
        remove_pending_files(&Some(dir.clone()), &pending);
        assert!(!inside.exists());
        assert!(outside.exists());
        std::fs::remove_file(&outside).ok();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn retry_read_recovers_after_transient_failures() {
        let attempts = AtomicUsize::new(0);
        let result = retry_read("test", 3, Duration::ZERO, || {
            let attempt = attempts.fetch_add(1, Ordering::Relaxed) + 1;
            if attempt < 3 {
                Err(format!("locked-{attempt}"))
            } else {
                Ok("files")
            }
        });
        assert_eq!(result.as_deref(), Ok("files"));
        assert_eq!(attempts.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn retry_read_returns_last_error_after_all_attempts() {
        let attempts = AtomicUsize::new(0);
        let result = retry_read::<(), _>("test", 3, Duration::ZERO, || {
            let attempt = attempts.fetch_add(1, Ordering::Relaxed) + 1;
            Err(format!("locked-{attempt}"))
        });
        assert_eq!(result, Err("locked-3".to_string()));
        assert_eq!(attempts.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn recent_duplicate_dedup_expires_after_the_short_window() {
        let now = Instant::now();
        let current = Snapshot {
            kind: ClipboardKind::Files,
            fingerprint: 42,
            text: None,
            files: vec!["a.txt".to_string()],
        };
        let last = current.clone();

        assert!(is_recent_same_snapshot(
            Some(&last),
            Some(now),
            &current,
            now + Duration::from_millis(399)
        ));
        assert!(!is_recent_same_snapshot(
            Some(&last),
            Some(now),
            &current,
            now + Duration::from_millis(401)
        ));
        let mut different = current.clone();
        different.fingerprint = 43;
        assert!(!is_recent_same_snapshot(
            Some(&last),
            Some(now),
            &different,
            now + Duration::from_millis(100)
        ));
    }
}
