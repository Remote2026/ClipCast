use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const DEFAULT_MAX_LOG_BYTES: u64 = 1024 * 1024;
const MAX_MESSAGE_CHARS: usize = 4000;

struct LoggerState {
    path: PathBuf,
    file: Option<File>,
    bytes: u64,
}

struct Logger {
    state: Mutex<LoggerState>,
    max_bytes: u64,
}

static LOGGER: OnceLock<Logger> = OnceLock::new();

impl Logger {
    fn open(path: PathBuf, max_bytes: u64) -> Result<Self, String> {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|error| format!("无法打开日志文件：{error}"))?;
        let bytes = file.metadata().map(|meta| meta.len()).unwrap_or(0);
        Ok(Self {
            state: Mutex::new(LoggerState {
                path,
                file: Some(file),
                bytes,
            }),
            max_bytes,
        })
    }

    fn write(&self, level: &str, category: &str, message: &str) {
        let line = format_line(level, category, message);
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.bytes.saturating_add(line.len() as u64) > self.max_bytes {
            Self::rotate(&mut state);
        }
        if let Some(file) = state.file.as_mut() {
            if file.write_all(line.as_bytes()).is_ok() {
                let _ = file.flush();
                state.bytes = state.bytes.saturating_add(line.len() as u64);
            }
        }
    }

    fn rotate(state: &mut LoggerState) {
        state.file.take();
        let rotated = state.path.with_file_name("clipcast.log.1");
        let _ = fs::remove_file(&rotated);
        if fs::rename(&state.path, &rotated).is_err() {
            let _ = fs::remove_file(&state.path);
        }
        match OpenOptions::new()
            .create(true)
            .append(true)
            .open(&state.path)
        {
            Ok(file) => {
                state.file = Some(file);
                state.bytes = 0;
            }
            Err(_) => {
                state.file = None;
                state.bytes = 0;
            }
        }
    }
}

fn format_line(level: &str, category: &str, message: &str) -> String {
    let normalized = message.replace(['\r', '\n'], " ");
    let truncated = normalized
        .chars()
        .take(MAX_MESSAGE_CHARS)
        .collect::<String>();
    format!(
        "[{}] [{level}] [{}] {truncated}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
        category.trim()
    )
}

pub fn init(dir: &Path) -> Result<PathBuf, String> {
    if let Some(existing) = path() {
        return Ok(existing);
    }
    fs::create_dir_all(dir).map_err(|error| format!("无法创建日志目录：{error}"))?;
    let target = dir.join("clipcast.log");
    let logger = Logger::open(target.clone(), DEFAULT_MAX_LOG_BYTES)?;
    if LOGGER.set(logger).is_err() {
        return path().ok_or_else(|| "日志系统已初始化但无法读取路径".to_string());
    }
    Ok(target)
}

pub fn path() -> Option<PathBuf> {
    LOGGER.get().map(|logger| {
        logger
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .path
            .clone()
    })
}

pub fn info(category: &str, message: impl AsRef<str>) {
    if let Some(logger) = LOGGER.get() {
        logger.write("INFO", category, message.as_ref());
    }
}

pub fn warn(category: &str, message: impl AsRef<str>) {
    if let Some(logger) = LOGGER.get() {
        logger.write("WARN", category, message.as_ref());
    }
}

pub fn error(category: &str, message: impl AsRef<str>) {
    if let Some(logger) = LOGGER.get() {
        logger.write("ERROR", category, message.as_ref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_line_sanitizes_newlines_and_limits_length() {
        let line = format_line("WARN", "test", &format!("a\nb\rc{}", "x".repeat(5000)));
        assert!(line.contains("a b c"));
        assert!(!line.contains('\n') || line.matches('\n').count() == 1);
        assert!(line.chars().count() < MAX_MESSAGE_CHARS + 100);
    }

    #[test]
    fn logger_rotates_when_limit_reached() {
        let dir = std::env::temp_dir().join(format!(
            "clipcast-log-test-{}",
            crate::security::random_token(8)
        ));
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("clipcast.log");
        let logger = Logger::open(target.clone(), 220).unwrap();
        logger.write("INFO", "test", &"a".repeat(140));
        logger.write("WARN", "test", &"b".repeat(140));

        let active = fs::read_to_string(&target).unwrap();
        let rotated = fs::read_to_string(dir.join("clipcast.log.1")).unwrap();
        assert!(active.contains("bbbb"));
        assert!(rotated.contains("aaaa"));
        assert!(!active.contains("aaaa"));

        fs::remove_dir_all(&dir).unwrap();
    }
}
