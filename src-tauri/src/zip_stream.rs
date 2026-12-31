use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use async_stream::stream;
use axum::body::Bytes;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use futures_util::Stream;
use tokio::sync::mpsc;

use crate::path_safety::resolve_in_root;

const MAX_ZIP_ENTRIES: usize = 2000;
const MAX_ZIP_DEPTH: usize = 12;
const MAX_ZIP_TOTAL_BYTES: u64 = 4 * 1024 * 1024 * 1024 - 1;

pub struct ZipItem {
    pub source: PathBuf,
    pub archive_name: String,
    pub is_dir: bool,
}

struct CentralEntry {
    name: Vec<u8>,
    crc: u32,
    compressed_size: u32,
    uncompressed_size: u32,
    offset: u32,
    is_dir: bool,
}

pub fn collect_items(
    root: &Path,
    selected_rel: &str,
    selected_is_dir: bool,
) -> Result<Vec<ZipItem>, String> {
    let selected = resolve_in_root(root, selected_rel)?;
    if !selected.exists() {
        return Err("共享内容不存在".to_string());
    }
    if !selected_is_dir {
        let name = selected
            .file_name()
            .map(|value| value.to_string_lossy().to_string())
            .unwrap_or_else(|| "file".to_string());
        return Ok(vec![ZipItem {
            source: selected,
            archive_name: name,
            is_dir: false,
        }]);
    }

    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let mut total_bytes = 0_u64;
    let root_name = selected
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| "folder".to_string());
    let mut stack = vec![(selected.clone(), root_name, 0_usize)];
    while let Some((directory, archive_root, depth)) = stack.pop() {
        if depth > MAX_ZIP_DEPTH {
            return Err("目录层级过深，已停止打包".to_string());
        }
        let entries =
            std::fs::read_dir(&directory).map_err(|error| format!("无法读取目录：{error}"))?;
        for entry in entries {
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
            let path = entry.path();
            let archive_name = format!("{archive_root}/{name}");
            let unique = archive_name.to_lowercase();
            if !seen.insert(unique) {
                return Err("压缩包内存在重名条目".to_string());
            }
            if items.len() >= MAX_ZIP_ENTRIES {
                return Err("目录文件数量过多，已停止打包".to_string());
            }
            let meta = entry
                .metadata()
                .map_err(|error| format!("无法读取目录项信息：{error}"))?;
            if meta.is_dir() {
                items.push(ZipItem {
                    source: path.clone(),
                    archive_name: archive_name.clone(),
                    is_dir: true,
                });
                stack.push((path, archive_name, depth + 1));
            } else {
                total_bytes = total_bytes.saturating_add(meta.len());
                if total_bytes > MAX_ZIP_TOTAL_BYTES {
                    return Err("目录体积过大，超过流式打包上限".to_string());
                }
                items.push(ZipItem {
                    source: path,
                    archive_name,
                    is_dir: false,
                });
            }
        }
    }
    items.sort_by(|left, right| left.archive_name.cmp(&right.archive_name));
    Ok(items)
}

pub fn build_stream(
    items: Vec<ZipItem>,
) -> impl Stream<Item = Result<Bytes, io::Error>> + Send + 'static {
    stream! {
        let (tx, mut rx) = mpsc::channel::<Result<Bytes, io::Error>>(16);
        tokio::task::spawn_blocking(move || {
            let mut writer = ChannelWriter { tx };
            if let Err(error) = write_archive(items, &mut writer) {
                let _ = writer.tx.blocking_send(Err(error));
            }
        });
        while let Some(chunk) = rx.recv().await {
            yield chunk;
        }
    }
}

fn write_archive(items: Vec<ZipItem>, writer: &mut impl Write) -> Result<(), io::Error> {
    let mut entries: Vec<CentralEntry> = Vec::new();
    let mut offset = 0_u32;

    for item in &items {
        let mut name = item.archive_name.replace('\\', "/").into_bytes();
        if item.is_dir && !name.ends_with(b"/") {
            name.push(b'/');
        }
        if name.is_empty() || name.len() > 4096 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid zip entry name",
            ));
        }
        let (dos_time, dos_date) = dos_time_date();
        write_u32(writer, 0x0403_4b50)?;
        write_u16(writer, 20)?;
        write_u16(writer, 0x0808)?;
        write_u16(writer, if item.is_dir { 0 } else { 8 })?;
        write_u16(writer, dos_time)?;
        write_u16(writer, dos_date)?;
        write_u32(writer, 0)?;
        write_u32(writer, 0)?;
        write_u32(writer, 0)?;
        write_u16(writer, name.len() as u16)?;
        write_u16(writer, 0)?;
        writer.write_all(&name)?;
        let local_offset = offset;
        offset = offset.saturating_add(30 + name.len() as u32);

        let mut crc = 0u32;
        let mut uncompressed_size = 0u64;
        let compressed_size;
        if item.is_dir {
            compressed_size = 0u64;
        } else {
            let mut source = File::open(&item.source)?;
            let mut buffer = [0u8; 64 * 1024];
            let mut encoder =
                DeflateEncoder::new(CompressedCounter::new(writer), Compression::default());
            let mut hasher = crc32fast::Hasher::new();
            loop {
                let read = source.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                uncompressed_size = uncompressed_size.saturating_add(read as u64);
                if uncompressed_size > u32::MAX as u64 {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "single file exceeds zip32 limit",
                    ));
                }
                hasher.update(&buffer[..read]);
                encoder.write_all(&buffer[..read])?;
            }
            let compressed = encoder.finish()?;
            crc = hasher.finalize();
            compressed_size = compressed.count;
        }
        write_u32(writer, 0x0807_4b50)?;
        write_u32(writer, crc)?;
        write_u32(writer, compressed_size as u32)?;
        write_u32(writer, uncompressed_size as u32)?;
        offset = offset.saturating_add(compressed_size as u32 + 16);

        entries.push(CentralEntry {
            name,
            crc,
            compressed_size: compressed_size as u32,
            uncompressed_size: uncompressed_size as u32,
            offset: local_offset,
            is_dir: item.is_dir,
        });
    }

    let central_start = offset;
    for entry in &entries {
        write_u32(writer, 0x0201_4b50)?;
        write_u16(writer, 0x0314)?;
        write_u16(writer, 20)?;
        write_u16(writer, 0x0808)?;
        write_u16(writer, if entry.is_dir { 0 } else { 8 })?;
        let (dos_time, dos_date) = dos_time_date();
        write_u16(writer, dos_time)?;
        write_u16(writer, dos_date)?;
        write_u32(writer, entry.crc)?;
        write_u32(writer, entry.compressed_size)?;
        write_u32(writer, entry.uncompressed_size)?;
        write_u16(writer, entry.name.len() as u16)?;
        write_u16(writer, 0)?;
        write_u16(writer, 0)?;
        write_u16(writer, 0)?;
        write_u16(writer, 0)?;
        write_u32(
            writer,
            if entry.is_dir {
                0x41ED_0010
            } else {
                0x81A4_0000
            },
        )?;
        write_u32(writer, entry.offset)?;
        writer.write_all(&entry.name)?;
        offset = offset.saturating_add(46 + entry.name.len() as u32);
    }
    let central_size = offset.saturating_sub(central_start);
    write_u32(writer, 0x0605_4b50)?;
    write_u16(writer, 0)?;
    write_u16(writer, 0)?;
    write_u16(writer, entries.len() as u16)?;
    write_u16(writer, entries.len() as u16)?;
    write_u32(writer, central_size)?;
    write_u32(writer, central_start)?;
    write_u16(writer, 0)?;
    writer.flush()
}

struct CompressedCounter<'a, W: Write> {
    inner: &'a mut W,
    count: u64,
}

impl<'a, W: Write> CompressedCounter<'a, W> {
    fn new(inner: &'a mut W) -> Self {
        Self { inner, count: 0 }
    }
}

impl<W: Write> Write for CompressedCounter<'_, W> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let count = self.inner.write(buffer)?;
        self.count = self.count.saturating_add(count as u64);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

struct ChannelWriter {
    tx: mpsc::Sender<Result<Bytes, io::Error>>,
}

impl Write for ChannelWriter {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        self.tx
            .blocking_send(Ok(Bytes::copy_from_slice(buffer)))
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "zip stream closed"))?;
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn write_u16(writer: &mut impl Write, value: u16) -> io::Result<()> {
    writer.write_all(&value.to_le_bytes())
}

fn write_u32(writer: &mut impl Write, value: u32) -> io::Result<()> {
    writer.write_all(&value.to_le_bytes())
}

fn dos_time_date() -> (u16, u16) {
    let now = chrono::Local::now();
    let time = ((now.format("%H").to_string().parse::<u16>().unwrap_or(0)) << 11)
        | ((now.format("%M").to_string().parse::<u16>().unwrap_or(0)) << 5)
        | ((now.format("%S").to_string().parse::<u16>().unwrap_or(0)) / 2);
    let date = (((now
        .format("%Y")
        .to_string()
        .parse::<u16>()
        .unwrap_or(1980)
        .saturating_sub(1980))
        & 0x7f)
        << 9)
        | ((now.format("%m").to_string().parse::<u16>().unwrap_or(1)) << 5)
        | (now.format("%d").to_string().parse::<u16>().unwrap_or(1));
    (time, date)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "clipcast-zip-{tag}-{}",
            crate::security::random_token(6)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn archive_roundtrip_writes_files_dirs_and_unix_modes() {
        let root = temp_dir("roundtrip");
        std::fs::write(root.join("a.txt"), b"alpha").unwrap();
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("sub").join("b.txt"), b"beta").unwrap();
        std::fs::write(root.join(".hidden"), b"secret").unwrap();

        let items = collect_items(&root, "", true).unwrap();
        let mut bytes = Vec::new();
        write_archive(items, &mut bytes).unwrap();

        let root_name = root.file_name().unwrap().to_string_lossy().to_string();
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let names: Vec<String> = (0..archive.len())
            .map(|index| archive.by_index(index).unwrap().name().to_string())
            .collect();
        assert!(names.contains(&format!("{root_name}/a.txt")));
        assert!(names.contains(&format!("{root_name}/sub/b.txt")));
        assert!(!names.iter().any(|name| name.contains(".hidden")));

        {
            let mut file = archive.by_name(&format!("{root_name}/a.txt")).unwrap();
            let mut content = String::new();
            file.read_to_string(&mut content).unwrap();
            assert_eq!(content, "alpha");
            assert_eq!(file.unix_mode(), Some(0o100644));
        }

        let dir = archive.by_name(&format!("{root_name}/sub/")).unwrap();
        assert_eq!(dir.unix_mode(), Some(0o040755));
        assert!(dir.is_dir());

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn collect_single_file_uses_file_name_in_archive() {
        let root = temp_dir("single");
        std::fs::write(root.join("note.txt"), b"hello").unwrap();
        let items = collect_items(&root, "note.txt", false).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].archive_name, "note.txt");
        assert!(!items[0].is_dir);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn collect_items_rejects_traversal_selection() {
        let root = temp_dir("traversal");
        assert!(collect_items(&root, "../anything", false).is_err());
        assert!(collect_items(&root, "../anything", true).is_err());
        std::fs::remove_dir_all(&root).ok();
    }
}
