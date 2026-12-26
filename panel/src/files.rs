use std::fs;
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll};

use axum::body::{Body, Bytes};
use axum::extract::Multipart;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, Utc};
use futures_core::Stream;
use tempfile::NamedTempFile;
use tokio::sync::mpsc;

use crate::archive::{self, ArchiveError};
use crate::drivers::home_dir;
use crate::models::{
    FileBreadcrumb, FileCompressResponse, FileContentResponse, FileContentSaveResponse, FileEntry,
    FileExtractResponse, FileOpResponse, FilesDeleteResponse, FilesListResponse,
    FilesUploadResponse, UploadedFileInfo,
};

pub const MAX_TEXT_CONTENT_BYTES: usize = 512 * 1024; // 512 KiB
pub const DEFAULT_MAX_UPLOAD_MB: u64 = 100;
const MIN_UPLOAD_MB: u64 = 1;
const MAX_UPLOAD_MB_CAP: u64 = 2048;
const STREAM_CHUNK_BYTES: usize = 64 * 1024;

// Valid 32x32 RGBA PNG emblem for demo sandbox (`www/logo.png`)
const DEMO_LOGO_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x20, 0x00, 0x00, 0x00, 0x20, 0x08, 0x06, 0x00, 0x00, 0x00, 0x73, 0x7a, 0x7a,
    0xf4, 0x00, 0x00, 0x00, 0x61, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x60, 0x80, 0x02, 0x7e,
    0x71, 0xad, 0xff, 0xf4, 0xc4, 0x0c, 0xe8, 0x60, 0xc0, 0x1c, 0x40, 0x6f, 0x8b, 0x31, 0x1c, 0x32,
    0xea, 0x00, 0x62, 0x14, 0x09, 0xec, 0x6c, 0x84, 0x63, 0x6a, 0xaa, 0x1d, 0x75, 0xc0, 0xe0, 0x75,
    0x00, 0xb2, 0x21, 0xe8, 0x98, 0x14, 0x07, 0x10, 0xa3, 0x77, 0xd4, 0x01, 0x43, 0xb3, 0x20, 0xb2,
    0xd8, 0xfb, 0x03, 0x2b, 0x1e, 0x75, 0xc0, 0xa8, 0x03, 0x46, 0x8e, 0x03, 0x68, 0x9e, 0x0d, 0x47,
    0x4b, 0xc2, 0x41, 0x57, 0x14, 0x8f, 0x36, 0x48, 0x46, 0x1d, 0x30, 0xda, 0x2f, 0x18, 0x96, 0x7d,
    0xc4, 0x41, 0xd3, 0x3b, 0x06, 0x00, 0xc3, 0x2f, 0xe2, 0x58, 0x48, 0x1c, 0x18, 0xcd, 0x00, 0x00,
    0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

// Valid small tar.gz archive for demo sandbox (`backups/poco-backup-2026-12-24.tar.gz`)
const DEMO_BACKUP_TAR_GZ: &[u8] = &[
    0x1f, 0x8b, 0x08, 0x00, 0xae, 0x2a, 0x2d, 0x6b, 0x02, 0xff, 0xed, 0xd2, 0x31, 0x0a, 0xc2, 0x40,
    0x14, 0x84, 0xe1, 0xad, 0x3d, 0xc5, 0xbb, 0xc0, 0xca, 0xee, 0xe3, 0x25, 0xe9, 0x55, 0xc4, 0x2e,
    0x5e, 0x21, 0xca, 0x0a, 0x22, 0x51, 0x49, 0x36, 0xe2, 0xf1, 0x5d, 0x52, 0x5a, 0x8b, 0x08, 0xfe,
    0x5f, 0x33, 0x30, 0xd5, 0x14, 0x73, 0xe8, 0x8e, 0x97, 0xe9, 0xee, 0xfb, 0xee, 0x7a, 0x3e, 0xa5,
    0x31, 0x2f, 0xf3, 0x33, 0xbb, 0x4f, 0x0b, 0x45, 0x6d, 0x36, 0x67, 0xf1, 0x9e, 0x21, 0x54, 0xe6,
    0x62, 0x15, 0x55, 0x9b, 0xaa, 0x31, 0x2b, 0x7d, 0x8c, 0xb5, 0x9a, 0x93, 0xe0, 0xbe, 0x60, 0x1a,
    0x73, 0x37, 0x94, 0x29, 0xee, 0x3f, 0xed, 0xdb, 0x75, 0x2b, 0x5b, 0x93, 0xdd, 0xad, 0x4f, 0x63,
    0x1a, 0x1e, 0x69, 0x90, 0x4d, 0xea, 0x6f, 0xb2, 0x9a, 0x7f, 0x21, 0x5e, 0x34, 0x68, 0xed, 0xa3,
    0x7a, 0xb5, 0x85, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0xfc, 0x8c, 0x17, 0xdd, 0x79, 0x2f, 0x8b, 0x00, 0x28, 0x00, 0x00,
];

#[derive(Debug)]
pub enum FileError {
    BadRequest(String),
    Forbidden(String),
    NotFound(String),
    Conflict(String),
    PayloadTooLarge(String),
    Internal(String),
}

impl FileError {
    pub fn into_response(self) -> Response {
        let (status, detail) = match self {
            Self::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            Self::Forbidden(m) => (StatusCode::FORBIDDEN, m),
            Self::NotFound(m) => (StatusCode::NOT_FOUND, m),
            Self::Conflict(m) => (StatusCode::CONFLICT, m),
            Self::PayloadTooLarge(m) => (StatusCode::PAYLOAD_TOO_LARGE, m),
            Self::Internal(m) => (StatusCode::INTERNAL_SERVER_ERROR, m),
        };
        (status, Json(serde_json::json!({ "detail": detail }))).into_response()
    }
}

pub struct FileManager {
    root: PathBuf,
    root_label: String,
    max_upload_mb: u64,
    _demo_tempdir: Option<tempfile::TempDir>,
}

impl FileManager {
    pub fn new_for_mode(mode: &str) -> Self {
        let max_upload_mb = configured_max_upload_mb();

        if let Ok(raw_root) = std::env::var("POCO_PANEL_FILES_ROOT") {
            let trimmed = raw_root.trim();
            if !trimmed.is_empty() {
                let p = PathBuf::from(trimmed);
                let _ = fs::create_dir_all(&p);
                let canonical = p.canonicalize().unwrap_or(p);
                return Self {
                    root_label: trimmed.to_string(),
                    root: canonical,
                    max_upload_mb,
                    _demo_tempdir: None,
                };
            }
        }

        if mode == "demo" {
            match tempfile::Builder::new()
                .prefix("poco-panel-demo-files-")
                .tempdir()
            {
                Ok(td) => {
                    let _ = seed_demo_workspace(td.path());
                    let canonical = td
                        .path()
                        .canonicalize()
                        .unwrap_or_else(|_| td.path().to_path_buf());
                    return Self {
                        root: canonical,
                        root_label: "/home/server (Demo)".to_string(),
                        max_upload_mb,
                        _demo_tempdir: Some(td),
                    };
                }
                Err(_) => {
                    let fallback = std::env::temp_dir().join("poco-panel-demo-files");
                    let _ = fs::create_dir_all(&fallback);
                    let _ = seed_demo_workspace(&fallback);
                    let canonical = fallback.canonicalize().unwrap_or(fallback);
                    return Self {
                        root: canonical,
                        root_label: "/home/server (Demo)".to_string(),
                        max_upload_mb,
                        _demo_tempdir: None,
                    };
                }
            }
        }

        let home = home_dir();
        let canonical = home.canonicalize().unwrap_or_else(|_| home.clone());
        let label = canonical.display().to_string();
        Self {
            root: canonical,
            root_label: label,
            max_upload_mb,
            _demo_tempdir: None,
        }
    }

    pub fn new_with_root(root: PathBuf, root_label: String, max_upload_mb: u64) -> Self {
        let canonical = root.canonicalize().unwrap_or(root);
        Self {
            root: canonical,
            root_label,
            max_upload_mb: max_upload_mb.clamp(MIN_UPLOAD_MB, MAX_UPLOAD_MB_CAP),
            _demo_tempdir: None,
        }
    }

    pub fn root_path(&self) -> &Path {
        &self.root
    }

    pub fn max_upload_mb(&self) -> u64 {
        self.max_upload_mb
    }

    pub fn max_upload_bytes(&self) -> usize {
        (self.max_upload_mb as usize).saturating_mul(1024 * 1024)
    }

    fn canonical_root(&self) -> Result<PathBuf, FileError> {
        self.root.canonicalize().map_err(|e| {
            FileError::Internal(format!("Direktori root berkas tidak dapat diakses: {e}"))
        })
    }

    fn resolve_existing(&self, raw_rel: &str) -> Result<(String, PathBuf, PathBuf), FileError> {
        let canonical_root = self.canonical_root()?;
        let segments = normalize_rel_path(raw_rel)?;
        let rel = segments.join("/");

        if is_sensitive_rel_path(&rel) {
            return Err(FileError::Forbidden(
                "Akses ke berkas sensitif ini diblokir demi keamanan.".to_string(),
            ));
        }

        let candidate = if rel.is_empty() {
            canonical_root.clone()
        } else {
            canonical_root.join(&rel)
        };

        let sym_meta = match fs::symlink_metadata(&candidate) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(FileError::NotFound(
                    "Berkas atau direktori tidak ditemukan.".to_string(),
                ));
            }
            Err(e) => {
                return Err(FileError::Forbidden(format!(
                    "Tidak dapat mengakses path tersebut: {e}"
                )));
            }
        };

        let canonical = match fs::canonicalize(&candidate) {
            Ok(c) => c,
            Err(e) => {
                if sym_meta.file_type().is_symlink() {
                    return Err(FileError::Forbidden(
                        "Symlink tidak valid atau mengarah keluar dari direktori root.".to_string(),
                    ));
                }
                if e.kind() == std::io::ErrorKind::NotFound {
                    return Err(FileError::NotFound(
                        "Berkas atau direktori tidak ditemukan.".to_string(),
                    ));
                }
                return Err(FileError::Forbidden(format!(
                    "Gagal memverifikasi path kanonikal: {e}"
                )));
            }
        };

        if !canonical.starts_with(&canonical_root) {
            return Err(FileError::Forbidden(
                "Akses keluar dari direktori root ditolak (symlink escape).".to_string(),
            ));
        }

        let canon_rel = rel_from_canonical(&canonical_root, &canonical);
        if is_sensitive_rel_path(&canon_rel) {
            return Err(FileError::Forbidden(
                "Akses ke berkas sensitif ini diblokir demi keamanan.".to_string(),
            ));
        }

        Ok((rel, canonical, canonical_root))
    }

    fn resolve_parent_and_name(
        &self,
        raw_rel: &str,
    ) -> Result<(String, PathBuf, String, PathBuf), FileError> {
        let segments = normalize_rel_path(raw_rel)?;
        if segments.is_empty() {
            return Err(FileError::Forbidden(
                "Operasi pada direktori root tidak diizinkan.".to_string(),
            ));
        }
        let rel = segments.join("/");
        if is_sensitive_rel_path(&rel) {
            return Err(FileError::Forbidden(
                "Modifikasi atau penghapusan berkas sensitif ini diblokir demi keamanan."
                    .to_string(),
            ));
        }
        let name = segments.last().unwrap().clone();
        let parent_rel = if segments.len() > 1 {
            segments[..segments.len() - 1].join("/")
        } else {
            String::new()
        };
        let (_, parent_abs, canonical_root) = self.resolve_existing(&parent_rel)?;
        if !parent_abs.is_dir() {
            return Err(FileError::BadRequest(
                "Direktori induk tidak valid.".to_string(),
            ));
        }
        let canon_parent_rel = rel_from_canonical(&canonical_root, &parent_abs);
        let canon_target_rel = join_rel(&canon_parent_rel, &name);
        if is_sensitive_rel_path(&canon_target_rel) {
            return Err(FileError::Forbidden(
                "Modifikasi atau penghapusan berkas sensitif ini diblokir demi keamanan."
                    .to_string(),
            ));
        }
        Ok((rel, parent_abs, name, canonical_root))
    }

    pub fn list_dir(&self, raw_rel: &str) -> Result<FilesListResponse, FileError> {
        let (rel, abs_dir, canonical_root) = self.resolve_existing(raw_rel)?;
        if !abs_dir.is_dir() {
            return Err(FileError::BadRequest(
                "Path yang diminta bukan sebuah direktori.".to_string(),
            ));
        }

        let read_dir = fs::read_dir(&abs_dir).map_err(|e| {
            FileError::Forbidden(format!("Gagal membaca isi direktori: {e}"))
        })?;

        let mut entries = Vec::new();
        let mut total_dirs = 0usize;
        let mut total_files = 0usize;
        let mut total_size_bytes = 0u64;

        for item in read_dir.flatten() {
            let name = item.file_name().to_string_lossy().to_string();
            let entry_path = item.path();

            let Ok(sym_meta) = fs::symlink_metadata(&entry_path) else {
                continue;
            };
            let is_symlink = sym_meta.file_type().is_symlink();
            if is_symlink {
                let Ok(canon) = fs::canonicalize(&entry_path) else {
                    continue;
                };
                if !canon.starts_with(&canonical_root) {
                    continue;
                }
                let canon_rel = rel_from_canonical(&canonical_root, &canon);
                if is_sensitive_rel_path(&canon_rel) {
                    continue;
                }
            }

            let Ok(meta) = fs::metadata(&entry_path) else {
                continue;
            };

            let is_dir = meta.is_dir();
            let size_bytes = if is_dir { 0 } else { meta.len() };
            let modified = meta
                .modified()
                .ok()
                .map(|st| {
                    let dt: DateTime<Utc> = st.into();
                    dt.format("%Y-%m-%dT%H:%M:%SZ").to_string()
                })
                .unwrap_or_default();

            let extension = if is_dir {
                String::new()
            } else {
                Path::new(&name)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                    .unwrap_or_default()
            };

            let is_image = !is_dir && is_previewable_image_ext(&extension);
            let is_text = !is_dir && !is_image && is_text_file(&name, &extension);
            let permissions = format_permissions(&meta);

            if is_dir {
                total_dirs += 1;
            } else {
                total_files += 1;
                total_size_bytes = total_size_bytes.saturating_add(size_bytes);
            }

            entries.push(FileEntry {
                path: join_rel(&rel, &name),
                name,
                is_dir,
                size_bytes,
                modified,
                extension,
                is_text,
                is_image,
                permissions,
            });
        }

        entries.sort_by(|a, b| {
            (!a.is_dir)
                .cmp(&(!b.is_dir))
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
                .then_with(|| a.name.cmp(&b.name))
        });

        let parent = if rel.is_empty() {
            None
        } else {
            match rel.rsplit_once('/') {
                Some((p, _)) => Some(p.to_string()),
                None => Some(String::new()),
            }
        };

        let mut breadcrumbs = vec![FileBreadcrumb {
            name: "Home".to_string(),
            path: String::new(),
        }];
        let mut acc = String::new();
        for seg in rel.split('/').filter(|s| !s.is_empty()) {
            acc = join_rel(&acc, seg);
            breadcrumbs.push(FileBreadcrumb {
                name: seg.to_string(),
                path: acc.clone(),
            });
        }

        Ok(FilesListResponse {
            root_label: self.root_label.clone(),
            path: rel,
            parent,
            breadcrumbs,
            total_dirs,
            total_files,
            total_size_bytes,
            max_upload_mb: self.max_upload_mb,
            entries,
        })
    }

    pub fn read_content(&self, raw_rel: &str) -> Result<FileContentResponse, FileError> {
        let (rel, abs_path, _) = self.resolve_existing(raw_rel)?;
        if rel.is_empty() || abs_path.is_dir() {
            return Err(FileError::BadRequest(
                "Path adalah direktori, bukan berkas teks.".to_string(),
            ));
        }

        let meta = fs::metadata(&abs_path).map_err(|e| {
            FileError::Internal(format!("Gagal membaca metadata berkas: {e}"))
        })?;
        let size_bytes = meta.len();
        let truncated = size_bytes > MAX_TEXT_CONTENT_BYTES as u64;

        let file = fs::File::open(&abs_path).map_err(|e| {
            FileError::Forbidden(format!("Gagal membuka berkas: {e}"))
        })?;
        let to_read = (size_bytes as usize).min(MAX_TEXT_CONTENT_BYTES);
        let mut buf = Vec::with_capacity(to_read);
        file.take(MAX_TEXT_CONTENT_BYTES as u64)
            .read_to_end(&mut buf)
            .map_err(|e| FileError::Internal(format!("Gagal membaca isi berkas: {e}")))?;

        if buf.contains(&0) {
            return Err(FileError::BadRequest(
                "Berkas ini adalah berkas biner dan tidak dapat dibuka di editor teks.".to_string(),
            ));
        }

        let content = match String::from_utf8(buf) {
            Ok(s) => s,
            Err(err) => {
                // If truncated at the 512 KiB boundary, allow trimming an incomplete trailing UTF-8 sequence.
                let utf8_err = err.utf8_error();
                if truncated && utf8_err.error_len().is_none() {
                    let valid_up_to = utf8_err.valid_up_to();
                    let bytes = err.into_bytes();
                    String::from_utf8(bytes[..valid_up_to].to_vec()).map_err(|_| {
                        FileError::BadRequest(
                            "Berkas ini bukan teks UTF-8 yang valid.".to_string(),
                        )
                    })?
                } else {
                    return Err(FileError::BadRequest(
                        "Berkas ini bukan teks UTF-8 yang valid dan tidak dapat diedit."
                            .to_string(),
                    ));
                }
            }
        };

        let name = Path::new(&rel)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| rel.clone());

        Ok(FileContentResponse {
            path: rel,
            name,
            size_bytes,
            content,
            truncated,
        })
    }

    pub fn save_content(
        &self,
        raw_rel: &str,
        content: &str,
    ) -> Result<FileContentSaveResponse, FileError> {
        if content.len() > MAX_TEXT_CONTENT_BYTES {
            return Err(FileError::BadRequest(
                "Ukuran berkas teks melebihi batas maksimum 512 KiB.".to_string(),
            ));
        }

        let (rel, parent_abs, name, canonical_root) = self.resolve_parent_and_name(raw_rel)?;
        let target_path = parent_abs.join(&name);

        let mut existing_mode: Option<u32> = None;
        if let Ok(sym_meta) = fs::symlink_metadata(&target_path) {
            if sym_meta.file_type().is_symlink() {
                let canon = fs::canonicalize(&target_path).map_err(|_| {
                    FileError::Forbidden(
                        "Symlink tujuan tidak valid atau mengarah keluar dari direktori root."
                            .to_string(),
                    )
                })?;
                if !canon.starts_with(&canonical_root) {
                    return Err(FileError::Forbidden(
                        "Menulis melalui symlink keluar dari direktori root ditolak.".to_string(),
                    ));
                }
                let canon_rel = rel_from_canonical(&canonical_root, &canon);
                if is_sensitive_rel_path(&canon_rel) {
                    return Err(FileError::Forbidden(
                        "Menimpa berkas sensitif diblokir demi keamanan.".to_string(),
                    ));
                }
            }
            if let Ok(meta) = fs::metadata(&target_path) {
                if meta.is_dir() {
                    return Err(FileError::BadRequest(
                        "Tidak dapat menyimpan teks ke path yang merupakan direktori.".to_string(),
                    ));
                }
                #[cfg(unix)]
                {
                    existing_mode = Some(meta.permissions().mode() & 0o7777);
                }
            }
        }

        let mut tmp = NamedTempFile::new_in(&parent_abs).map_err(|e| {
            FileError::Internal(format!("Gagal membuat berkas sementara: {e}"))
        })?;
        tmp.write_all(content.as_bytes()).map_err(|e| {
            FileError::Internal(format!("Gagal menulis isi berkas: {e}"))
        })?;
        tmp.as_file().sync_all().map_err(|e| {
            FileError::Internal(format!("Gagal menyinkronkan berkas ke disk: {e}"))
        })?;

        #[cfg(unix)]
        {
            let mode = existing_mode.unwrap_or(0o644);
            let _ = fs::set_permissions(tmp.path(), fs::Permissions::from_mode(mode));
        }

        tmp.persist(&target_path).map_err(|e| {
            FileError::Internal(format!("Gagal menyimpan berkas secara atomik: {e}"))
        })?;

        let size_bytes = content.len() as u64;
        Ok(FileContentSaveResponse {
            ok: true,
            path: rel.clone(),
            size_bytes,
            message: format!("Berkas '{rel}' berhasil disimpan ({size_bytes} byte)."),
        })
    }

    pub fn mkdir(&self, parent_raw: &str, name_raw: &str) -> Result<FileOpResponse, FileError> {
        let clean_name = validate_single_segment(name_raw)?;
        let (parent_rel, parent_abs, canonical_root) = self.resolve_existing(parent_raw)?;
        if !parent_abs.is_dir() {
            return Err(FileError::BadRequest(
                "Direktori induk bukan folder yang valid.".to_string(),
            ));
        }

        let new_rel = join_rel(&parent_rel, &clean_name);
        if is_sensitive_rel_path(&new_rel) {
            return Err(FileError::Forbidden(
                "Nama folder tersebut dilindungi demi keamanan.".to_string(),
            ));
        }
        let canon_parent_rel = rel_from_canonical(&canonical_root, &parent_abs);
        if is_sensitive_rel_path(&join_rel(&canon_parent_rel, &clean_name)) {
            return Err(FileError::Forbidden(
                "Nama folder tersebut dilindungi demi keamanan.".to_string(),
            ));
        }

        let target = parent_abs.join(&clean_name);
        if fs::symlink_metadata(&target).is_ok() {
            return Err(FileError::Conflict(format!(
                "Folder atau berkas '{clean_name}' sudah ada."
            )));
        }

        fs::create_dir(&target).map_err(|e| {
            FileError::Internal(format!("Gagal membuat folder '{clean_name}': {e}"))
        })?;

        Ok(FileOpResponse {
            ok: true,
            path: new_rel.clone(),
            message: format!("Folder '{clean_name}' berhasil dibuat."),
        })
    }

    pub fn rename_or_move(
        &self,
        src_raw: &str,
        new_name_opt: Option<&str>,
        dest_dir_opt: Option<&str>,
    ) -> Result<FileOpResponse, FileError> {
        let (src_rel, src_parent_abs, src_name, canonical_root) =
            self.resolve_parent_and_name(src_raw)?;
        let src_entry = src_parent_abs.join(&src_name);

        let src_sym_meta = match fs::symlink_metadata(&src_entry) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(FileError::NotFound(
                    "Berkas atau folder sumber tidak ditemukan.".to_string(),
                ));
            }
            Err(e) => {
                return Err(FileError::Forbidden(format!(
                    "Tidak dapat mengakses sumber: {e}"
                )));
            }
        };

        let src_canonical = fs::canonicalize(&src_entry).map_err(|_| {
            FileError::Forbidden(
                "Symlink sumber tidak valid atau mengarah keluar dari direktori root.".to_string(),
            )
        })?;
        if !src_canonical.starts_with(&canonical_root) {
            return Err(FileError::Forbidden(
                "Akses keluar dari direktori root ditolak (symlink escape).".to_string(),
            ));
        }
        let src_canon_rel = rel_from_canonical(&canonical_root, &src_canonical);
        if is_sensitive_rel_path(&src_canon_rel)
            || is_sensitive_container(&src_canon_rel, &src_canonical)
            || is_sensitive_container(&src_rel, &src_entry)
        {
            return Err(FileError::Forbidden(
                "Berkas atau folder sensitif ini tidak boleh diubah nama atau dipindahkan."
                    .to_string(),
            ));
        }

        let trimmed_new_name = new_name_opt
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if trimmed_new_name.is_none() && dest_dir_opt.is_none() {
            return Err(FileError::BadRequest(
                "Masukkan nama baru atau direktori tujuan.".to_string(),
            ));
        }

        let final_name = match trimmed_new_name {
            Some(n) => validate_single_segment(n)?,
            None => src_name.clone(),
        };

        let (dst_dir_rel, dst_dir_abs) = match dest_dir_opt {
            Some(d) => {
                let (rel, abs, _) = self.resolve_existing(d)?;
                if !abs.is_dir() {
                    return Err(FileError::BadRequest(
                        "Direktori tujuan bukan folder yang valid.".to_string(),
                    ));
                }
                (rel, abs)
            }
            None => {
                let parent_rel = match src_rel.rsplit_once('/') {
                    Some((p, _)) => p.to_string(),
                    None => String::new(),
                };
                (parent_rel, src_parent_abs.clone())
            }
        };

        let dst_rel = join_rel(&dst_dir_rel, &final_name);
        let canon_dst_dir_rel = rel_from_canonical(&canonical_root, &dst_dir_abs);
        let canon_dst_rel = join_rel(&canon_dst_dir_rel, &final_name);
        if is_sensitive_rel_path(&dst_rel) || is_sensitive_rel_path(&canon_dst_rel) {
            return Err(FileError::Forbidden(
                "Tujuan tersebut dilindungi demi keamanan.".to_string(),
            ));
        }

        let dst_entry = dst_dir_abs.join(&final_name);
        if src_entry == dst_entry {
            return Ok(FileOpResponse {
                ok: true,
                path: dst_rel,
                message: "Tidak ada perubahan nama atau lokasi.".to_string(),
            });
        }

        // Prevent moving a directory into itself or any of its descendants
        if !src_sym_meta.file_type().is_symlink()
            && src_canonical.is_dir()
            && (dst_dir_abs == src_canonical || dst_dir_abs.starts_with(&src_canonical))
        {
            return Err(FileError::BadRequest(
                "Tidak dapat memindahkan folder ke dalam dirinya sendiri.".to_string(),
            ));
        }

        if fs::symlink_metadata(&dst_entry).is_ok() {
            return Err(FileError::Conflict(format!(
                "Tujuan '{dst_rel}' sudah ada."
            )));
        }

        fs::rename(&src_entry, &dst_entry).map_err(|e| {
            FileError::Internal(format!("Gagal mengubah nama atau memindahkan berkas: {e}"))
        })?;

        Ok(FileOpResponse {
            ok: true,
            path: dst_rel.clone(),
            message: format!("Berhasil dipindahkan/diubah menjadi '{dst_rel}'."),
        })
    }

    pub fn delete_paths(&self, raw_paths: &[String]) -> Result<FilesDeleteResponse, FileError> {
        if raw_paths.is_empty() {
            return Err(FileError::BadRequest(
                "Pilih minimal satu berkas atau folder untuk dihapus.".to_string(),
            ));
        }

        // Phase 1: Validate every target before deleting anything
        let mut targets: Vec<(PathBuf, bool)> = Vec::with_capacity(raw_paths.len());
        for raw in raw_paths {
            let (rel, parent_abs, name, canonical_root) = self.resolve_parent_and_name(raw)?;
            let entry_path = parent_abs.join(&name);

            let sym_meta = match fs::symlink_metadata(&entry_path) {
                Ok(m) => m,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    return Err(FileError::NotFound(format!(
                        "Berkas atau folder '{rel}' tidak ditemukan."
                    )));
                }
                Err(e) => {
                    return Err(FileError::Forbidden(format!(
                        "Tidak dapat mengakses '{rel}': {e}"
                    )));
                }
            };

            let is_symlink = sym_meta.file_type().is_symlink();
            let canonical = fs::canonicalize(&entry_path).map_err(|_| {
                FileError::Forbidden(
                    "Symlink tidak valid atau mengarah keluar dari direktori root.".to_string(),
                )
            })?;
            if !canonical.starts_with(&canonical_root) {
                return Err(FileError::Forbidden(
                    "Akses keluar dari direktori root ditolak (symlink escape).".to_string(),
                ));
            }

            let canon_rel = rel_from_canonical(&canonical_root, &canonical);
            if is_sensitive_rel_path(&canon_rel)
                || is_sensitive_container(&canon_rel, &canonical)
                || is_sensitive_container(&rel, &entry_path)
            {
                return Err(FileError::Forbidden(
                    "Berkas atau folder sensitif ini tidak boleh dihapus.".to_string(),
                ));
            }

            let remove_as_dir = !is_symlink && sym_meta.is_dir();
            if !targets.iter().any(|(p, _)| p == &entry_path) {
                targets.push((entry_path, remove_as_dir));
            }
        }

        // Phase 2: Perform deletions
        let mut deleted = 0usize;
        for (target, is_dir) in targets {
            if fs::symlink_metadata(&target).is_err() {
                continue;
            }
            if is_dir {
                fs::remove_dir_all(&target).map_err(|e| {
                    FileError::Internal(format!("Gagal menghapus folder: {e}"))
                })?;
            } else {
                fs::remove_file(&target).map_err(|e| {
                    FileError::Internal(format!("Gagal menghapus berkas: {e}"))
                })?;
            }
            deleted += 1;
        }

        Ok(FilesDeleteResponse {
            ok: true,
            deleted,
            message: format!("{deleted} item berhasil dihapus."),
        })
    }

    pub fn prepare_download(
        &self,
        raw_rel: &str,
        want_inline: bool,
    ) -> Result<PreparedDownload, FileError> {
        let (rel, abs_path, _) = self.resolve_existing(raw_rel)?;
        if rel.is_empty() || abs_path.is_dir() {
            return Err(FileError::BadRequest(
                "Tidak dapat mengunduh direktori secara langsung.".to_string(),
            ));
        }

        let meta = fs::metadata(&abs_path).map_err(|e| {
            FileError::Internal(format!("Gagal membaca metadata berkas: {e}"))
        })?;
        let size_bytes = meta.len();
        let file = fs::File::open(&abs_path).map_err(|e| {
            FileError::Forbidden(format!("Gagal membuka berkas untuk diunduh: {e}"))
        })?;

        let name = Path::new(&rel)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "download".to_string());

        let (content_type, inline_safe) = classify_download_mime(&name);
        let disposition_kind = if want_inline && inline_safe {
            "inline"
        } else {
            "attachment"
        };
        let content_disposition = build_content_disposition(disposition_kind, &name);

        Ok(PreparedDownload {
            file,
            size_bytes,
            content_type,
            content_disposition,
        })
    }

    pub async fn handle_upload(
        &self,
        target_dir_raw: &str,
        overwrite: bool,
        mut multipart: Multipart,
    ) -> Result<FilesUploadResponse, FileError> {
        let (base_rel, base_abs, canonical_root) = self.resolve_existing(target_dir_raw)?;
        if !base_abs.is_dir() {
            return Err(FileError::BadRequest(
                "Direktori tujuan unggahan bukan folder yang valid.".to_string(),
            ));
        }

        let max_bytes = self.max_upload_bytes();
        let mut total_written: usize = 0;
        let mut uploaded: Vec<UploadedFileInfo> = Vec::new();

        loop {
            let next = multipart.next_field().await.map_err(|err| {
                if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
                    FileError::PayloadTooLarge(format!(
                        "Ukuran unggahan melebihi batas maksimum {} MiB.",
                        self.max_upload_mb
                    ))
                } else {
                    FileError::BadRequest(format!("Data multipart tidak valid: {}", err.body_text()))
                }
            })?;

            let Some(mut field) = next else {
                break;
            };

            let field_name = field.name().unwrap_or("").to_string();
            let raw_filename = match field.file_name() {
                Some(f) if !f.is_empty() => f.to_string(),
                _ => {
                    if matches!(field_name.as_str(), "file" | "files" | "files[]") {
                        return Err(FileError::BadRequest(
                            "Nama berkas unggahan tidak boleh kosong.".to_string(),
                        ));
                    }
                    continue;
                }
            };

            let rel_segments = sanitize_upload_rel_path(&raw_filename)?;
            let subdir_segments = &rel_segments[..rel_segments.len() - 1];
            let orig_name = rel_segments.last().unwrap().clone();

            // Create/verify any optional nested subdirs for folder drag-and-drop
            let mut cur_rel = base_rel.clone();
            let mut cur_abs = base_abs.clone();
            for sub in subdir_segments {
                cur_rel = join_rel(&cur_rel, sub);
                if is_sensitive_rel_path(&cur_rel) {
                    return Err(FileError::Forbidden(
                        "Mengunggah ke path sensitif diblokir demi keamanan.".to_string(),
                    ));
                }
                let next_dir = cur_abs.join(sub);
                match fs::symlink_metadata(&next_dir) {
                    Ok(m) => {
                        if m.file_type().is_symlink() {
                            let canon = fs::canonicalize(&next_dir).map_err(|_| {
                                FileError::Forbidden(
                                    "Symlink tujuan tidak valid atau keluar dari root.".to_string(),
                                )
                            })?;
                            if !canon.starts_with(&canonical_root) {
                                return Err(FileError::Forbidden(
                                    "Akses keluar dari direktori root ditolak.".to_string(),
                                ));
                            }
                            if !canon.is_dir() {
                                return Err(FileError::BadRequest(
                                    "Subpath unggahan bertabrakan dengan berkas yang sudah ada."
                                        .to_string(),
                                ));
                            }
                            cur_abs = canon;
                        } else if !m.is_dir() {
                            return Err(FileError::BadRequest(
                                "Subpath unggahan bertabrakan dengan berkas yang sudah ada."
                                    .to_string(),
                            ));
                        } else {
                            cur_abs = next_dir;
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        fs::create_dir(&next_dir).map_err(|err| {
                            FileError::Internal(format!(
                                "Gagal membuat subfolder unggahan '{sub}': {err}"
                            ))
                        })?;
                        cur_abs = next_dir.canonicalize().map_err(|err| {
                            FileError::Internal(format!("Gagal memverifikasi subfolder: {err}"))
                        })?;
                        if !cur_abs.starts_with(&canonical_root) {
                            return Err(FileError::Forbidden(
                                "Akses keluar dari direktori root ditolak.".to_string(),
                            ));
                        }
                    }
                    Err(e) => {
                        return Err(FileError::Forbidden(format!(
                            "Tidak dapat mengakses subfolder unggahan: {e}"
                        )));
                    }
                }
            }

            // Pick final filename (auto-suffix when overwrite == false)
            let final_name = if overwrite {
                orig_name
            } else {
                choose_non_colliding_name(&cur_abs, &orig_name)
            };

            let final_rel = join_rel(&cur_rel, &final_name);
            let canon_parent_rel = rel_from_canonical(&canonical_root, &cur_abs);
            let canon_final_rel = join_rel(&canon_parent_rel, &final_name);
            if is_sensitive_rel_path(&final_rel) || is_sensitive_rel_path(&canon_final_rel) {
                return Err(FileError::Forbidden(
                    "Mengunggah atau menimpa berkas sensitif ini diblokir demi keamanan."
                        .to_string(),
                ));
            }

            let target_path = cur_abs.join(&final_name);
            let mut existing_mode: Option<u32> = None;
            if let Ok(sym_meta) = fs::symlink_metadata(&target_path) {
                if sym_meta.file_type().is_symlink() {
                    let canon = fs::canonicalize(&target_path).map_err(|_| {
                        FileError::Forbidden(
                            "Symlink tujuan tidak valid atau keluar dari direktori root."
                                .to_string(),
                        )
                    })?;
                    if !canon.starts_with(&canonical_root) {
                        return Err(FileError::Forbidden(
                            "Menimpa symlink keluar dari direktori root ditolak.".to_string(),
                        ));
                    }
                    if is_sensitive_rel_path(&rel_from_canonical(&canonical_root, &canon)) {
                        return Err(FileError::Forbidden(
                            "Menimpa berkas sensitif diblokir demi keamanan.".to_string(),
                        ));
                    }
                }
                if let Ok(meta) = fs::metadata(&target_path) {
                    if meta.is_dir() {
                        return Err(FileError::BadRequest(format!(
                            "Tidak dapat menimpa folder '{final_name}' dengan berkas."
                        )));
                    }
                    #[cfg(unix)]
                    {
                        existing_mode = Some(meta.permissions().mode() & 0o7777);
                    }
                }
            }

            let mut tmp = NamedTempFile::new_in(&cur_abs).map_err(|e| {
                FileError::Internal(format!("Gagal membuat berkas sementara unggahan: {e}"))
            })?;
            let mut file_bytes: u64 = 0;

            while let Some(chunk) = field.chunk().await.map_err(|err| {
                if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
                    FileError::PayloadTooLarge(format!(
                        "Ukuran unggahan melebihi batas maksimum {} MiB.",
                        self.max_upload_mb
                    ))
                } else {
                    FileError::BadRequest(format!("Gagal membaca stream unggahan: {}", err.body_text()))
                }
            })? {
                total_written = total_written.saturating_add(chunk.len());
                if total_written > max_bytes {
                    return Err(FileError::PayloadTooLarge(format!(
                        "Ukuran unggahan melebihi batas maksimum {} MiB.",
                        self.max_upload_mb
                    )));
                }
                tmp.write_all(&chunk).map_err(|e| {
                    FileError::Internal(format!("Gagal menyimpan potongan unggahan: {e}"))
                })?;
                file_bytes = file_bytes.saturating_add(chunk.len() as u64);
            }

            tmp.flush().map_err(|e| {
                FileError::Internal(format!("Gagal menyelesaikan penulisan unggahan: {e}"))
            })?;

            #[cfg(unix)]
            {
                let mode = existing_mode.unwrap_or(0o644);
                let _ = fs::set_permissions(tmp.path(), fs::Permissions::from_mode(mode));
            }

            tmp.persist(&target_path).map_err(|e| {
                FileError::Internal(format!("Gagal menyimpan berkas unggahan: {e}"))
            })?;

            uploaded.push(UploadedFileInfo {
                name: final_name,
                path: final_rel,
                size_bytes: file_bytes,
            });
        }

        if uploaded.is_empty() {
            return Err(FileError::BadRequest(
                "Tidak ada berkas yang diunggah.".to_string(),
            ));
        }

        let count = uploaded.len();
        Ok(FilesUploadResponse {
            ok: true,
            uploaded,
            message: format!("{count} berkas berhasil diunggah."),
        })
    }

    pub fn compress_paths(
        &self,
        raw_paths: &[String],
        archive_name: Option<&str>,
        dest_dir: Option<&str>,
    ) -> Result<FileCompressResponse, FileError> {
        if raw_paths.is_empty() {
            return Err(FileError::BadRequest(
                "Pilih minimal satu berkas atau folder untuk dikompresi.".to_string(),
            ));
        }

        let canonical_root = self.canonical_root()?;
        let mut resolved: Vec<(String, PathBuf, String)> = Vec::with_capacity(raw_paths.len());
        let mut first_parent_rel = String::new();

        for (idx, raw) in raw_paths.iter().enumerate() {
            let (rel, abs_path, _) = self.resolve_existing(raw)?;
            if rel.is_empty() {
                return Err(FileError::Forbidden(
                    "Kompresi seluruh direktori root tidak diizinkan.".to_string(),
                ));
            }
            let canon_rel = rel_from_canonical(&canonical_root, &abs_path);
            if is_sensitive_rel_path(&rel)
                || is_sensitive_rel_path(&canon_rel)
                || is_sensitive_container(&rel, &abs_path)
                || is_sensitive_container(&canon_rel, &abs_path)
            {
                return Err(FileError::Forbidden(
                    "Berkas atau folder sensitif tidak boleh dikompresi demi keamanan."
                        .to_string(),
                ));
            }
            if idx == 0 {
                first_parent_rel = match rel.rsplit_once('/') {
                    Some((p, _)) => p.to_string(),
                    None => String::new(),
                };
            }
            let base_name = rel
                .rsplit('/')
                .next()
                .unwrap_or(&rel)
                .to_string();
            if !resolved.iter().any(|(_, p, _)| p == &abs_path) {
                resolved.push((rel, abs_path, base_name));
            }
        }

        // Resolve destination directory
        let target_dir_raw = dest_dir
            .map(str::trim)
            .unwrap_or(&first_parent_rel);
        let (dest_rel, dest_abs, _) = self.resolve_existing(target_dir_raw)?;
        if !dest_abs.is_dir() {
            return Err(FileError::BadRequest(
                "Direktori tujuan kompresi bukan folder yang valid.".to_string(),
            ));
        }

        // Build non-colliding entry names inside ZIP
        let mut name_counts: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        for (_, _, base) in &resolved {
            *name_counts.entry(base.clone()).or_insert(0) += 1;
        }
        let items: Vec<(String, PathBuf)> = resolved
            .iter()
            .map(|(rel, abs, base)| {
                let entry_name = if name_counts.get(base).copied().unwrap_or(0) > 1 {
                    rel.clone()
                } else {
                    base.clone()
                };
                (entry_name, abs.clone())
            })
            .collect();

        // Choose final archive filename
        let requested_name = match archive_name.map(str::trim).filter(|s| !s.is_empty()) {
            Some(n) => {
                let mut valid = validate_single_segment(n)?;
                if !valid.to_ascii_lowercase().ends_with(".zip") {
                    valid.push_str(".zip");
                }
                valid
            }
            None => {
                if resolved.len() == 1 {
                    format!("{}.zip", resolved[0].2)
                } else {
                    format!("arsip-{}.zip", Utc::now().format("%Y%m%d-%H%M%S"))
                }
            }
        };
        let final_name = choose_non_colliding_name(&dest_abs, &requested_name);
        let out_rel = join_rel(&dest_rel, &final_name);
        let canon_dest_rel = rel_from_canonical(&canonical_root, &dest_abs);
        let canon_out_rel = join_rel(&canon_dest_rel, &final_name);
        if is_sensitive_rel_path(&out_rel) || is_sensitive_rel_path(&canon_out_rel) {
            return Err(FileError::Forbidden(
                "Lokasi tujuan arsip dilindungi demi keamanan.".to_string(),
            ));
        }

        let dest_zip = dest_abs.join(&final_name);
        let (size_bytes, file_count) =
            archive::create_zip_archive(&canonical_root, &items, &dest_zip)
                .map_err(map_archive_error)?;

        Ok(FileCompressResponse {
            ok: true,
            path: out_rel.clone(),
            size_bytes,
            file_count,
            message: format!(
                "Arsip '{out_rel}' berhasil dibuat ({file_count} berkas, {size_bytes} byte)."
            ),
        })
    }

    pub fn extract_archive(
        &self,
        raw_path: &str,
        dest_dir_opt: Option<&str>,
    ) -> Result<FileExtractResponse, FileError> {
        let (rel, abs_archive, canonical_root) = self.resolve_existing(raw_path)?;
        if rel.is_empty() || abs_archive.is_dir() {
            return Err(FileError::BadRequest(
                "Path arsip harus berupa berkas arsip, bukan direktori.".to_string(),
            ));
        }
        if archive::detect_archive_format(&abs_archive).is_none() {
            return Err(FileError::BadRequest(
                "Format arsip tidak didukung. Gunakan .zip, .tar.gz, .tgz, atau .tar.".to_string(),
            ));
        }

        let (dest_rel, dest_abs) = match dest_dir_opt.map(str::trim) {
            Some(d) => self.resolve_or_create_dir(d, &canonical_root)?,
            None => {
                let parent_rel = match rel.rsplit_once('/') {
                    Some((p, _)) => p.to_string(),
                    None => String::new(),
                };
                let (p_rel, p_abs, _) = self.resolve_existing(&parent_rel)?;
                if !p_abs.is_dir() {
                    return Err(FileError::BadRequest(
                        "Direktori induk arsip tidak valid.".to_string(),
                    ));
                }
                (p_rel, p_abs)
            }
        };

        let summary = archive::extract_archive_file(
            &abs_archive,
            &dest_abs,
            Some(&canonical_root),
            false,
        )
        .map_err(map_archive_error)?;

        let display_dest = if dest_rel.is_empty() {
            "/".to_string()
        } else {
            dest_rel.clone()
        };

        Ok(FileExtractResponse {
            ok: true,
            dest_dir: dest_rel,
            extracted_files: summary.extracted_files,
            total_bytes: summary.total_bytes,
            message: format!(
                "Berhasil mengekstrak {} berkas ({} byte) ke '{display_dest}'.",
                summary.extracted_files, summary.total_bytes
            ),
        })
    }

    fn resolve_or_create_dir(
        &self,
        raw_rel: &str,
        canonical_root: &Path,
    ) -> Result<(String, PathBuf), FileError> {
        let segs = normalize_rel_path(raw_rel)?;
        let mut cur_rel = String::new();
        let mut cur_abs = canonical_root.to_path_buf();

        for seg in &segs {
            cur_rel = join_rel(&cur_rel, seg);
            if is_sensitive_rel_path(&cur_rel) {
                return Err(FileError::Forbidden(
                    "Direktori tujuan dilindungi demi keamanan.".to_string(),
                ));
            }
            let next = cur_abs.join(seg);
            match fs::symlink_metadata(&next) {
                Ok(m) => {
                    if m.file_type().is_symlink() {
                        let canon = fs::canonicalize(&next).map_err(|_| {
                            FileError::Forbidden(
                                "Symlink tujuan tidak valid atau keluar dari direktori root."
                                    .to_string(),
                            )
                        })?;
                        if !canon.starts_with(canonical_root) {
                            return Err(FileError::Forbidden(
                                "Akses keluar dari direktori root ditolak.".to_string(),
                            ));
                        }
                        if !canon.is_dir() {
                            return Err(FileError::BadRequest(
                                "Tujuan ekstraksi bukan sebuah folder.".to_string(),
                            ));
                        }
                        cur_abs = canon;
                    } else if !m.is_dir() {
                        return Err(FileError::BadRequest(
                            "Tujuan ekstraksi bukan sebuah folder.".to_string(),
                        ));
                    } else {
                        cur_abs = next;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    fs::create_dir(&next).map_err(|err| {
                        FileError::Internal(format!("Gagal membuat folder tujuan '{seg}': {err}"))
                    })?;
                    cur_abs = next.canonicalize().map_err(|err| {
                        FileError::Internal(format!("Gagal memverifikasi folder tujuan: {err}"))
                    })?;
                    if !cur_abs.starts_with(canonical_root) {
                        return Err(FileError::Forbidden(
                            "Akses keluar dari direktori root ditolak.".to_string(),
                        ));
                    }
                }
                Err(e) => {
                    return Err(FileError::Forbidden(format!(
                        "Tidak dapat mengakses direktori tujuan: {e}"
                    )));
                }
            }
        }

        let canon_rel = rel_from_canonical(canonical_root, &cur_abs);
        if is_sensitive_rel_path(&canon_rel) {
            return Err(FileError::Forbidden(
                "Direktori tujuan dilindungi demi keamanan.".to_string(),
            ));
        }

        Ok((cur_rel, cur_abs))
    }
}

fn map_archive_error(err: ArchiveError) -> FileError {
    match err {
        ArchiveError::BadRequest(m) => FileError::BadRequest(m),
        ArchiveError::Forbidden(m) => FileError::Forbidden(m),
        ArchiveError::LimitExceeded(m) => FileError::PayloadTooLarge(m),
        ArchiveError::Internal(m) => FileError::Internal(m),
    }
}

pub struct PreparedDownload {
    pub file: fs::File,
    pub size_bytes: u64,
    pub content_type: &'static str,
    pub content_disposition: String,
}

impl PreparedDownload {
    pub fn into_response(self) -> Response {
        let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(4);
        let mut file = self.file;
        tokio::task::spawn_blocking(move || {
            let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
            loop {
                match file.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if tx
                            .blocking_send(Ok(Bytes::copy_from_slice(&buf[..n])))
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = tx.blocking_send(Err(e));
                        break;
                    }
                }
            }
        });

        let body = Body::from_stream(ChunkReceiverStream { rx });
        let mut builder = Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, self.content_type)
            .header(header::CONTENT_LENGTH, self.size_bytes.to_string())
            .header("x-content-type-options", "nosniff");

        if let Ok(disp) = HeaderValue::from_str(&self.content_disposition) {
            builder = builder.header(header::CONTENT_DISPOSITION, disp);
        }

        builder
            .body(body)
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
    }
}

struct ChunkReceiverStream {
    rx: mpsc::Receiver<Result<Bytes, std::io::Error>>,
}

impl Stream for ChunkReceiverStream {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.rx.poll_recv(cx)
    }
}

// ---------------------------------------------------------------------------
// Validation, Classification & Security Helpers
// ---------------------------------------------------------------------------

fn configured_max_upload_mb() -> u64 {
    std::env::var("POCO_PANEL_MAX_UPLOAD_MB")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(|v| v.clamp(MIN_UPLOAD_MB, MAX_UPLOAD_MB_CAP))
        .unwrap_or(DEFAULT_MAX_UPLOAD_MB)
}

pub fn normalize_rel_path(raw: &str) -> Result<Vec<String>, FileError> {
    if raw.contains('\0') {
        return Err(FileError::BadRequest(
            "Path mengandung karakter null tidak valid.".to_string(),
        ));
    }
    if raw.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7f) {
        return Err(FileError::BadRequest(
            "Path mengandung karakter kontrol yang tidak diizinkan.".to_string(),
        ));
    }
    if raw.contains('\\') {
        return Err(FileError::BadRequest(
            "Path tidak boleh mengandung karakter backslash (\\).".to_string(),
        ));
    }
    if raw.starts_with('/') {
        return Err(FileError::BadRequest(
            "Path absolut tidak diizinkan; gunakan path relatif.".to_string(),
        ));
    }

    let trimmed = raw.trim_end_matches('/');
    if trimmed.is_empty() || trimmed == "." {
        return Ok(Vec::new());
    }

    let mut segments = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(FileError::BadRequest(
                "Path traversal ('..') tidak diizinkan.".to_string(),
            ));
        }
        if seg.len() > 255 {
            return Err(FileError::BadRequest(
                "Nama berkas atau folder terlalu panjang (maks 255 byte).".to_string(),
            ));
        }
        segments.push(seg.to_string());
    }

    Ok(segments)
}

pub fn validate_single_segment(raw: &str) -> Result<String, FileError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(FileError::BadRequest(
            "Nama berkas atau folder tidak boleh kosong.".to_string(),
        ));
    }
    if trimmed == "." || trimmed == ".." {
        return Err(FileError::BadRequest(
            "Nama '.' atau '..' tidak diizinkan.".to_string(),
        ));
    }
    if trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7f)
    {
        return Err(FileError::BadRequest(
            "Nama berkas atau folder mengandung karakter tidak valid.".to_string(),
        ));
    }
    if trimmed.len() > 255 {
        return Err(FileError::BadRequest(
            "Nama berkas atau folder terlalu panjang (maks 255 byte).".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

pub fn sanitize_upload_rel_path(raw: &str) -> Result<Vec<String>, FileError> {
    if raw.contains('\0') || raw.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7f) {
        return Err(FileError::BadRequest(
            "Nama berkas unggahan mengandung karakter tidak valid.".to_string(),
        ));
    }
    let normalized = raw.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(FileError::BadRequest(
            "Nama berkas unggahan tidak boleh berupa path absolut.".to_string(),
        ));
    }
    let mut segs = Vec::new();
    for part in normalized.split('/') {
        let p = part.trim();
        if p.is_empty() || p == "." {
            continue;
        }
        if p == ".." {
            return Err(FileError::BadRequest(
                "Nama berkas unggahan mengandung path traversal ('..') yang tidak diizinkan."
                    .to_string(),
            ));
        }
        if p.len() > 255 {
            return Err(FileError::BadRequest(
                "Nama berkas unggahan terlalu panjang (maks 255 byte).".to_string(),
            ));
        }
        segs.push(p.to_string());
    }
    if segs.is_empty() {
        return Err(FileError::BadRequest(
            "Nama berkas unggahan tidak valid.".to_string(),
        ));
    }
    Ok(segs)
}

pub fn is_sensitive_rel_path(rel_path: &str) -> bool {
    let norm = rel_path.trim_matches('/');
    if norm.is_empty() {
        return false;
    }
    if norm == ".config/poco-panel.env" || norm.starts_with(".config/poco-panel.env/") {
        return true;
    }
    if norm == ".ssh/authorized_keys" || norm.starts_with(".ssh/authorized_keys/") {
        return true;
    }
    if let Some(rest) = norm.strip_prefix(".ssh/") {
        let first = rest.split('/').next().unwrap_or("");
        if first.starts_with("id_") {
            return true;
        }
    }
    false
}

/// Checks whether deleting or renaming a directory would move/delete a protected sensitive file.
fn is_sensitive_container(rel_path: &str, abs_path: &Path) -> bool {
    let norm = rel_path.trim_matches('/');
    if !abs_path.is_dir() {
        return false;
    }
    if norm == ".config" {
        return fs::symlink_metadata(abs_path.join("poco-panel.env")).is_ok();
    }
    if norm == ".ssh" {
        if fs::symlink_metadata(abs_path.join("authorized_keys")).is_ok() {
            return true;
        }
        if let Ok(entries) = fs::read_dir(abs_path) {
            for e in entries.flatten() {
                if e.file_name().to_string_lossy().starts_with("id_") {
                    return true;
                }
            }
        }
    }
    false
}

fn join_rel(base: &str, name: &str) -> String {
    if base.is_empty() {
        name.to_string()
    } else {
        format!("{base}/{name}")
    }
}

fn rel_from_canonical(canonical_root: &Path, canonical_path: &Path) -> String {
    canonical_path
        .strip_prefix(canonical_root)
        .ok()
        .map(|p| {
            p.components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        })
        .unwrap_or_default()
}

pub fn choose_non_colliding_name(dir: &Path, orig_name: &str) -> String {
    if fs::symlink_metadata(dir.join(orig_name)).is_err() {
        return orig_name.to_string();
    }
    let (stem, ext_with_dot) = split_stem_and_ext(orig_name);
    for idx in 1..10_000usize {
        let candidate = format!("{stem} ({idx}){ext_with_dot}");
        if fs::symlink_metadata(dir.join(&candidate)).is_err() {
            return candidate;
        }
    }
    format!("{stem} ({}){ext_with_dot}", Utc::now().timestamp())
}

fn split_stem_and_ext(filename: &str) -> (&str, &str) {
    if let Some(dot_idx) = filename.rfind('.') {
        // Keep dotfiles like `.bashrc` intact without treating the whole name as an extension
        if dot_idx > 0 {
            return (&filename[..dot_idx], &filename[dot_idx..]);
        }
    }
    (filename, "")
}

fn is_previewable_image_ext(ext: &str) -> bool {
    matches!(
        ext,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "avif"
    )
}

fn is_text_file(name: &str, ext: &str) -> bool {
    if matches!(
        ext,
        "txt"
            | "md"
            | "markdown"
            | "yml"
            | "yaml"
            | "json"
            | "toml"
            | "ini"
            | "cfg"
            | "conf"
            | "env"
            | "sh"
            | "bash"
            | "zsh"
            | "py"
            | "rs"
            | "js"
            | "mjs"
            | "cjs"
            | "ts"
            | "tsx"
            | "jsx"
            | "css"
            | "scss"
            | "html"
            | "htm"
            | "xml"
            | "svg"
            | "sql"
            | "log"
            | "csv"
            | "service"
            | "timer"
            | "socket"
            | "caddy"
            | "nginx"
            | "dockerfile"
            | "gitignore"
            | "editorconfig"
            | "properties"
            | "go"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "java"
            | "php"
            | "rb"
            | "lua"
            | "lock"
    ) {
        return true;
    }

    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "caddyfile"
            | "dockerfile"
            | "makefile"
            | "readme"
            | "license"
            | "changelog"
            | ".env"
            | ".gitignore"
            | ".dockerignore"
            | ".bashrc"
            | ".profile"
            | ".zshrc"
    )
}

/// Returns `(Content-Type, inline_safe)` for `/api/files/download`.
/// HTML, SVG, XML, and binary payloads are ALWAYS `inline_safe = false` to prevent stored XSS.
pub fn classify_download_mime(filename: &str) -> (&'static str, bool) {
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        // Safe raster images (non-SVG)
        "png" => ("image/png", true),
        "jpg" | "jpeg" => ("image/jpeg", true),
        "gif" => ("image/gif", true),
        "webp" => ("image/webp", true),
        "bmp" => ("image/bmp", true),
        "ico" => ("image/x-icon", true),
        "avif" => ("image/avif", true),
        // PDF
        "pdf" => ("application/pdf", true),
        // Active / scriptable markup: NEVER inline!
        "html" | "htm" | "xhtml" => ("text/html; charset=utf-8", false),
        "svg" | "svgz" => ("image/svg+xml", false),
        "xml" => ("application/xml; charset=utf-8", false),
        // Common archives / binaries: NEVER inline
        "gz" | "tgz" => ("application/gzip", false),
        "zip" => ("application/zip", false),
        "tar" => ("application/x-tar", false),
        "xz" => ("application/x-xz", false),
        "zst" => ("application/zstd", false),
        // Safe plain text / code / config: served as text/plain when inline
        _ if is_text_file(filename, &ext) => ("text/plain; charset=utf-8", true),
        _ => ("application/octet-stream", false),
    }
}

pub fn build_content_disposition(kind: &str, filename: &str) -> String {
    let ascii_fallback: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ' | '(' | ')') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let ascii_fallback = if ascii_fallback.trim().is_empty() {
        "download".to_string()
    } else {
        ascii_fallback
    };

    let mut encoded = String::with_capacity(filename.len());
    for &b in filename.as_bytes() {
        let is_unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if is_unreserved {
            encoded.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut encoded, "%{b:02X}");
        }
    }

    format!("{kind}; filename=\"{ascii_fallback}\"; filename*=UTF-8''{encoded}")
}

fn format_permissions(meta: &fs::Metadata) -> String {
    #[cfg(unix)]
    {
        format!("{:04o}", meta.permissions().mode() & 0o7777)
    }
    #[cfg(not(unix))]
    {
        if meta.permissions().readonly() {
            "0444".to_string()
        } else {
            "0644".to_string()
        }
    }
}

// ---------------------------------------------------------------------------
// Demo Sandbox Seeder
// ---------------------------------------------------------------------------

fn seed_demo_workspace(root: &Path) -> std::io::Result<()> {
    for rel_dir in [
        "stacks/homeserver/caddy",
        "backups",
        "scripts",
        "notes",
        "www",
    ] {
        fs::create_dir_all(root.join(rel_dir))?;
    }

    fs::write(
        root.join("stacks/homeserver/docker-compose.yml"),
        concat!(
            "services:\n",
            "  9router:\n",
            "    image: ghcr.io/decolua/9router:latest\n",
            "    container_name: 9router\n",
            "    restart: unless-stopped\n",
            "    ports:\n",
            "      - \"127.0.0.1:20128:20128\"\n",
            "\n",
            "  uptime-kuma:\n",
            "    image: louislam/uptime-kuma:1\n",
            "    container_name: uptime-kuma\n",
            "    restart: unless-stopped\n",
            "    ports:\n",
            "      - \"127.0.0.1:3001:3001\"\n",
            "\n",
            "  caddy:\n",
            "    image: caddy:2-alpine\n",
            "    container_name: caddy\n",
            "    restart: unless-stopped\n",
            "    volumes:\n",
            "      - ./caddy/Caddyfile:/etc/caddy/Caddyfile:ro\n",
        ),
    )?;

    fs::write(
        root.join("stacks/homeserver/caddy/Caddyfile"),
        concat!(
            "# Caddyfile POCO F4 Home Server (Demo)\n",
            "# JANGAN reverse_proxy port admin privat (:7777, :8787, :20128, :3001)\n",
            ":80 {\n",
            "  encode zstd gzip\n",
            "  root * /srv/sites/default\n",
            "  file_server\n",
            "}\n",
        ),
    )?;

    fs::write(
        root.join("backups/poco-backup-2026-12-24.tar.gz"),
        DEMO_BACKUP_TAR_GZ,
    )?;

    let script_path = root.join("scripts/backup-homeserver.sh");
    fs::write(
        &script_path,
        concat!(
            "#!/usr/bin/env bash\n",
            "set -euo pipefail\n",
            "BACKUP_DIR=\"$HOME/backups\"\n",
            "mkdir -p \"$BACKUP_DIR\"\n",
            "echo \"[$(date -u +%FT%TZ)] Menjalankan backup POCO F4 Home Server...\"\n",
        ),
    )?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(&script_path, fs::Permissions::from_mode(0o755));
    }

    fs::write(
        root.join("notes/catatan-server.md"),
        concat!(
            "# Catatan POCO F4 Home Server\n\n",
            "- Perangkat: POCO F4 (munch) + Ubuntu 24.04 ARM64\n",
            "- Panel: POCO Panel v2.1.0 dengan Tab Berkas bawaan\n",
            "- Bypass Charging aktif di rentang 40% - 60% untuk menjaga kesehatan baterai.\n",
        ),
    )?;

    fs::write(
        root.join("www/index.html"),
        concat!(
            "<!DOCTYPE html>\n",
            "<html lang=\"id\">\n",
            "<head><meta charset=\"utf-8\"><title>POCO F4 Home Server</title></head>\n",
            "<body>\n",
            "  <h1>Halo dari POCO F4 Home Server!</h1>\n",
            "  <p>Dihosting ringan langsung lewat Caddy + Cloudflare Tunnel.</p>\n",
            "</body>\n",
            "</html>\n",
        ),
    )?;

    fs::write(root.join("www/logo.png"), DEMO_LOGO_PNG)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_rel_path_blocks_traversal_and_absolute() {
        assert_eq!(normalize_rel_path("").unwrap(), Vec::<String>::new());
        assert_eq!(normalize_rel_path(".").unwrap(), Vec::<String>::new());
        assert_eq!(
            normalize_rel_path("stacks/homeserver/").unwrap(),
            vec!["stacks", "homeserver"]
        );

        for bad in [
            "..",
            "../etc/passwd",
            "stacks/../../etc/passwd",
            "/etc/passwd",
            "stacks\\homeserver",
            "foo\0bar",
            "foo\nbar",
        ] {
            assert!(
                normalize_rel_path(bad).is_err(),
                "expected rejection for path: {bad:?}"
            );
        }
    }

    #[test]
    fn test_sensitive_rel_path_detection() {
        for blocked in [
            ".config/poco-panel.env",
            ".ssh/id_rsa",
            ".ssh/id_ed25519",
            ".ssh/id_ed25519.pub",
            ".ssh/authorized_keys",
        ] {
            assert!(
                is_sensitive_rel_path(blocked),
                "expected sensitive path to be blocked: {blocked}"
            );
        }

        for allowed in [
            "notes/catatan-server.md",
            ".config/poco-panel-links.json",
            ".ssh/known_hosts",
            "stacks/homeserver/docker-compose.yml",
        ] {
            assert!(
                !is_sensitive_rel_path(allowed),
                "expected normal path to be allowed: {allowed}"
            );
        }
    }

    #[test]
    fn test_download_mime_and_xss_inline_guard() {
        assert_eq!(classify_download_mime("logo.png"), ("image/png", true));
        assert_eq!(classify_download_mime("photo.webp"), ("image/webp", true));
        assert_eq!(classify_download_mime("doc.pdf"), ("application/pdf", true));
        assert_eq!(
            classify_download_mime("catatan.md"),
            ("text/plain; charset=utf-8", true)
        );

        // HTML, SVG, XML, archives MUST NOT be allowed inline
        assert_eq!(
            classify_download_mime("index.html"),
            ("text/html; charset=utf-8", false)
        );
        assert_eq!(
            classify_download_mime("evil.svg"),
            ("image/svg+xml", false)
        );
        assert_eq!(
            classify_download_mime("backup.tar.gz"),
            ("application/gzip", false)
        );
    }

    #[test]
    fn test_collision_auto_suffix() {
        let td = tempfile::tempdir().unwrap();
        assert_eq!(choose_non_colliding_name(td.path(), "note.txt"), "note.txt");
        fs::write(td.path().join("note.txt"), "a").unwrap();
        assert_eq!(
            choose_non_colliding_name(td.path(), "note.txt"),
            "note (1).txt"
        );
        fs::write(td.path().join("note (1).txt"), "b").unwrap();
        assert_eq!(
            choose_non_colliding_name(td.path(), "note.txt"),
            "note (2).txt"
        );

        fs::write(td.path().join("README"), "r").unwrap();
        assert_eq!(
            choose_non_colliding_name(td.path(), "README"),
            "README (1)"
        );
    }
}
