//! Streaming upload body assembler (`bodyParts`) reading attachments and plugin files in fixed
//! 48 KiB chunks (3-byte aligned for base64) up to `NET_UPLOAD_BYTES` without buffering the whole
//! upload in memory.

use std::fs::File;
use std::io::{self, Read};
use std::sync::{Arc, Mutex};

use flash_plugin_protocol::base64;
use flash_plugin_protocol::capability::{BodyPart, BodyPartEncoding};
use flash_plugin_protocol::limits::{NET_UPLOAD_BYTES, NET_UPLOAD_MAX_PARTS};

use crate::CapError;
use crate::files::read_exact_positional;
use crate::store_ops::LaneStores;
use crate::system::{HandleTable, is_handle_ref};

/// Chunk size read per positional I/O call (48 KiB = 49,152 bytes, exact multiple of 3 so base64
/// streaming never emits mid-stream padding).
const STREAM_CHUNK_BYTES: usize = 48 * 1024;

#[derive(Debug)]
enum PreparedPart {
    Bytes(Arc<[u8]>),
    File {
        file: Arc<File>,
        start: u64,
        raw_len: u64,
        base64: bool,
    },
}

/// Validated, reopenable streaming representation of `net.fetch` `bodyParts`.
#[derive(Debug, Clone)]
pub(crate) struct PreparedBodyParts {
    parts: Arc<[PreparedPart]>,
    total_bytes: u64,
}

impl PreparedBodyParts {
    /// Opens and validates every part up front, computing the exact wire `Content-Length` without
    /// loading file payloads into memory.
    pub(crate) fn prepare(
        stores: &Mutex<LaneStores>,
        handles: &HandleTable,
        parts: &[BodyPart],
    ) -> Result<Self, CapError> {
        if parts.len() > NET_UPLOAD_MAX_PARTS {
            return Err(CapError::quota("too many upload body parts"));
        }
        let mut prepared = Vec::with_capacity(parts.len());
        let mut total_bytes: u64 = 0;

        for part in parts {
            match part {
                BodyPart::Text { text } => {
                    let wire_len = text.len() as u64;
                    total_bytes = add_upload_bytes(total_bytes, wire_len)?;
                    prepared.push(PreparedPart::Bytes(Arc::from(text.as_bytes())));
                }
                BodyPart::File {
                    file,
                    offset,
                    length,
                    encoding,
                } => {
                    let (handle, file_len) = open_part_file(stores, handles, file)?;
                    let (start, raw_len) = validate_strict_range(file_len, *offset, *length)?;
                    let is_base64 = *encoding == Some(BodyPartEncoding::Base64);
                    let wire_len = if is_base64 {
                        raw_len.div_ceil(3).saturating_mul(4)
                    } else {
                        raw_len
                    };
                    total_bytes = add_upload_bytes(total_bytes, wire_len)?;
                    prepared.push(PreparedPart::File {
                        file: handle,
                        start,
                        raw_len,
                        base64: is_base64,
                    });
                }
            }
        }

        Ok(Self {
            parts: Arc::from(prepared),
            total_bytes,
        })
    }

    /// Exact total wire byte count for `Content-Length`.
    #[must_use]
    pub(crate) fn total_bytes(&self) -> u64 {
        self.total_bytes
    }

    /// Opens a fresh independent reader over the prepared parts (safe to call again on 307/308
    /// redirects because every file read is positional).
    #[must_use]
    pub(crate) fn open_reader(&self) -> Box<dyn Read + Send> {
        Box::new(BodyPartsReader {
            parts: Arc::clone(&self.parts),
            part_idx: 0,
            part_offset: 0,
            buf: Vec::new(),
            buf_pos: 0,
        })
    }
}

fn add_upload_bytes(current: u64, add: u64) -> Result<u64, CapError> {
    let next = current.saturating_add(add);
    if next > NET_UPLOAD_BYTES {
        return Err(CapError::quota("upload body exceeds limit"));
    }
    Ok(next)
}

fn open_part_file(
    stores: &Mutex<LaneStores>,
    handles: &HandleTable,
    path: &str,
) -> Result<(Arc<File>, u64), CapError> {
    if is_handle_ref(path) {
        let handle = handles
            .get_file(path)
            .ok_or_else(|| CapError::not_found("file handle not found"))?;
        let meta = handle
            .metadata()
            .map_err(|_| CapError::internal("file handle stat failed"))?;
        Ok((handle, meta.len()))
    } else {
        let guard = stores
            .lock()
            .map_err(|_| CapError::internal("store lock poisoned"))?;
        let (file, len) = guard.files.open_regular_file(path)?;
        Ok((Arc::new(file), len))
    }
}

fn validate_strict_range(
    file_len: u64,
    offset: Option<u64>,
    length: Option<u64>,
) -> Result<(u64, u64), CapError> {
    let start = offset.unwrap_or(0);
    if start > file_len {
        return Err(CapError::invalid_params("offset past end of file"));
    }
    let avail = file_len - start;
    let raw_len = match length {
        Some(len) if len > avail => {
            return Err(CapError::invalid_params("range past end of file"));
        }
        Some(len) => len,
        None => avail,
    };
    Ok((start, raw_len))
}

struct BodyPartsReader {
    parts: Arc<[PreparedPart]>,
    part_idx: usize,
    part_offset: u64,
    buf: Vec<u8>,
    buf_pos: usize,
}

impl Read for BodyPartsReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        loop {
            if self.buf_pos < self.buf.len() {
                let avail = &self.buf[self.buf_pos..];
                let n = avail.len().min(out.len());
                out[..n].copy_from_slice(&avail[..n]);
                self.buf_pos += n;
                if self.buf_pos == self.buf.len() {
                    self.buf.clear();
                    self.buf_pos = 0;
                }
                return Ok(n);
            }
            let Some(part) = self.parts.get(self.part_idx) else {
                return Ok(0);
            };
            match part {
                PreparedPart::Bytes(bytes) => {
                    let pos = usize::try_from(self.part_offset).unwrap_or(bytes.len());
                    if pos >= bytes.len() {
                        self.part_idx += 1;
                        self.part_offset = 0;
                        continue;
                    }
                    let rem = &bytes[pos..];
                    let n = rem.len().min(out.len());
                    out[..n].copy_from_slice(&rem[..n]);
                    self.part_offset += n as u64;
                    return Ok(n);
                }
                PreparedPart::File {
                    file,
                    start,
                    raw_len,
                    base64: use_b64,
                } => {
                    if self.part_offset >= *raw_len {
                        self.part_idx += 1;
                        self.part_offset = 0;
                        continue;
                    }
                    let remaining = *raw_len - self.part_offset;
                    let take = usize::try_from(remaining.min(STREAM_CHUNK_BYTES as u64))
                        .unwrap_or(STREAM_CHUNK_BYTES);
                    let mut raw = vec![0u8; take];
                    read_exact_positional(file, *start + self.part_offset, &mut raw)
                        .map_err(|e| io::Error::other(e.message))?;
                    self.part_offset += take as u64;
                    self.buf = if *use_b64 {
                        base64::encode(&raw).into_bytes()
                    } else {
                        raw
                    };
                    self.buf_pos = 0;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Read;
    use std::sync::Arc;

    use super::*;
    use crate::budget::{SystemCapClock, WriteBudget};
    use crate::cache::CacheStore;
    use crate::files::FilesStore;
    use crate::storage::StorageStore;

    #[test]
    fn streams_multi_chunk_raw_and_base64_parts_identically_across_reopens() {
        let dir = flash_testkit::Scratch::new("cap", "upload-stream");
        let data_dir = dir.path().join("data");
        let state_dir = dir.path().join("state");
        fs::create_dir_all(&data_dir).unwrap();
        fs::create_dir_all(&state_dir).unwrap();

        // 150 KiB binary file (> 3 chunks of 48 KiB, non-multiple of 3 to verify final padding).
        let file_bytes: Vec<u8> = (0..(150 * 1024 + 2))
            .map(|i| u8::try_from(i % 251).unwrap())
            .collect();
        fs::write(data_dir.join("payload.bin"), &file_bytes).unwrap();

        let att_path = dir.path().join("att.bin");
        let att_bytes: Vec<u8> = (0..=(100 * 1024))
            .map(|i| u8::try_from((i * 7) % 256).unwrap())
            .collect();
        fs::write(&att_path, &att_bytes).unwrap();
        let att_file = Arc::new(fs::File::open(&att_path).unwrap());

        let stores = Mutex::new(LaneStores {
            storage: StorageStore::new(state_dir.clone()),
            cache: CacheStore::new(&state_dir),
            files: FilesStore::new(data_dir),
            budget: WriteBudget::new(Arc::new(SystemCapClock::default())),
        });
        let handles = HandleTable::new();
        handles.insert(
            "att:0".to_owned(),
            crate::system::HandleRecord {
                file: att_file,
                path: None,
            },
        );

        let parts = vec![
            BodyPart::Text {
                text: "--boundary\r\n".to_owned(),
            },
            BodyPart::File {
                file: "payload.bin".to_owned(),
                offset: None,
                length: None,
                encoding: Some(BodyPartEncoding::Base64),
            },
            BodyPart::Text {
                text: "\r\n--mid\r\n".to_owned(),
            },
            BodyPart::File {
                file: "att:0".to_owned(),
                offset: Some(10),
                length: Some(80 * 1024),
                encoding: None,
            },
            BodyPart::Text {
                text: "\r\n--end--\r\n".to_owned(),
            },
        ];

        let prepared = PreparedBodyParts::prepare(&stores, &handles, &parts).unwrap();

        let mut expected = Vec::new();
        expected.extend_from_slice(b"--boundary\r\n");
        expected.extend_from_slice(base64::encode(&file_bytes).as_bytes());
        expected.extend_from_slice(b"\r\n--mid\r\n");
        expected.extend_from_slice(&att_bytes[10..(10 + 80 * 1024)]);
        expected.extend_from_slice(b"\r\n--end--\r\n");

        assert_eq!(prepared.total_bytes(), expected.len() as u64);

        // Read twice with odd small buffer sizes to verify reopen + chunking boundaries.
        for _ in 0..2 {
            let mut reader = prepared.open_reader();
            let mut out = Vec::new();
            let mut tmp = [0u8; 1021];
            loop {
                let n = reader.read(&mut tmp).unwrap();
                if n == 0 {
                    break;
                }
                out.extend_from_slice(&tmp[..n]);
            }
            assert_eq!(out, expected);
        }
    }
}
