use std::fs;
use std::io::{Cursor, Read, Seek, Write};
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use tempfile::NamedTempFile;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::files::is_sensitive_rel_path;
use crate::models::ArchiveEntryInfo;

pub const MAX_ARCHIVE_BYTES: u64 = 256 * 1024 * 1024; // 256 MiB
pub const MAX_ARCHIVE_ENTRIES: usize = 2_000;
pub const MAX_INSPECT_ENTRIES: usize = 300;
const COPY_BUF_BYTES: usize = 32 * 1024;

#[derive(Debug)]
pub enum ArchiveError {
    BadRequest(String),
    Forbidden(String),
    LimitExceeded(String),
    Internal(String),
}

impl std::fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(m)
            | Self::Forbidden(m)
            | Self::LimitExceeded(m)
            | Self::Internal(m) => write!(f, "{m}"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExtractSummary {
    pub extracted_files: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct InspectSummary {
    pub size_bytes: u64,
    pub total_entries: usize,
    pub truncated: bool,
    pub entries: Vec<ArchiveEntryInfo>,
}

/// Validates and normalizes an archive entry path against Zip-Slip / Tar-Slip attacks.
/// Rejects absolute paths, backslashes, `..`, control chars, Windows drive prefixes,
/// and sensitive homelab paths.
pub fn sanitize_archive_entry_path(raw: &str) -> Result<Vec<String>, ArchiveError> {
    if raw.contains('\0') || raw.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7f) {
        return Err(ArchiveError::BadRequest(
            "Entri arsip mengandung karakter kontrol tidak valid.".to_string(),
        ));
    }
    if raw.contains('\\') {
        return Err(ArchiveError::BadRequest(
            "Entri arsip tidak boleh mengandung backslash (\\).".to_string(),
        ));
    }
    if raw.starts_with('/') {
        return Err(ArchiveError::BadRequest(
            "Entri arsip dengan path absolut ditolak (Zip-Slip/Tar-Slip).".to_string(),
        ));
    }
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(ArchiveError::BadRequest(
            "Entri arsip dengan prefix drive ditolak.".to_string(),
        ));
    }

    let mut segments = Vec::new();
    for seg in raw.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(ArchiveError::BadRequest(
                "Entri arsip mengandung path traversal ('..') yang ditolak (Zip-Slip/Tar-Slip)."
                    .to_string(),
            ));
        }
        if seg.len() > 255 {
            return Err(ArchiveError::BadRequest(
                "Nama berkas di dalam arsip terlalu panjang (maks 255 byte).".to_string(),
            ));
        }
        segments.push(seg.to_string());
    }

    let rel = segments.join("/");
    if !rel.is_empty() && is_sensitive_rel_path(&rel) {
        return Err(ArchiveError::Forbidden(format!(
            "Arsip mengandung path sensitif yang diblokir: '{rel}'"
        )));
    }

    Ok(segments)
}

fn check_zip_entry_mode(unix_mode: Option<u32>, entry_name: &str) -> Result<(), ArchiveError> {
    if let Some(mode) = unix_mode {
        let file_type = mode & 0o170000;
        // 0 means unset/DOS attributes; 0o100000 is regular file; 0o040000 is directory.
        // Reject symlinks (0o120000) and special device/FIFO/socket entries.
        if file_type != 0 && file_type != 0o100000 && file_type != 0o040000 {
            return Err(ArchiveError::Forbidden(format!(
                "Entri arsip symlink atau berkas khusus ditolak demi keamanan: '{entry_name}'"
            )));
        }
    }
    Ok(())
}

fn rel_from_root(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .ok()
        .map(|p| {
            p.components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        })
        .unwrap_or_default()
}

fn check_dest_sensitive(
    fm_root_opt: Option<&Path>,
    canonical_dest: &Path,
    segments: &[String],
) -> Result<(), ArchiveError> {
    let rel = segments.join("/");
    if !rel.is_empty() && is_sensitive_rel_path(&rel) {
        return Err(ArchiveError::Forbidden(format!(
            "Ekstraksi ke path sensitif diblokir: '{rel}'"
        )));
    }
    if let Some(fm_root) = fm_root_opt {
        let dest_rel = rel_from_root(fm_root, canonical_dest);
        let full_rel = if dest_rel.is_empty() {
            rel
        } else if rel.is_empty() {
            dest_rel
        } else {
            format!("{dest_rel}/{rel}")
        };
        if !full_rel.is_empty() && is_sensitive_rel_path(&full_rel) {
            return Err(ArchiveError::Forbidden(format!(
                "Ekstraksi ke path sensitif diblokir: '{full_rel}'"
            )));
        }
    }
    Ok(())
}

fn ensure_safe_subdirs(
    canonical_dest: &Path,
    dir_segments: &[String],
) -> Result<PathBuf, ArchiveError> {
    let mut current = canonical_dest.to_path_buf();
    for seg in dir_segments {
        let next = current.join(seg);
        match fs::symlink_metadata(&next) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(ArchiveError::Forbidden(
                        "Ekstraksi melalui symlink yang sudah ada ditolak demi keamanan."
                            .to_string(),
                    ));
                }
                if !meta.is_dir() {
                    return Err(ArchiveError::BadRequest(format!(
                        "Path tujuan '{seg}' bertabrakan dengan berkas yang sudah ada."
                    )));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&next).map_err(|err| {
                    ArchiveError::Internal(format!("Gagal membuat direktori '{seg}': {err}"))
                })?;
            }
            Err(e) => {
                return Err(ArchiveError::Internal(format!(
                    "Gagal memeriksa direktori tujuan '{seg}': {e}"
                )));
            }
        }
        let canon_next = fs::canonicalize(&next).map_err(|e| {
            ArchiveError::Internal(format!("Gagal memverifikasi direktori tujuan: {e}"))
        })?;
        if !canon_next.starts_with(canonical_dest) {
            return Err(ArchiveError::Forbidden(
                "Ekstraksi keluar dari direktori tujuan ditolak.".to_string(),
            ));
        }
        current = canon_next;
    }
    Ok(current)
}

fn copy_bounded_to_file<R: Read>(
    reader: &mut R,
    target_path: &Path,
    total_bytes: &mut u64,
    max_bytes: u64,
) -> Result<u64, ArchiveError> {
    if let Ok(meta) = fs::symlink_metadata(target_path) {
        if meta.file_type().is_symlink() {
            return Err(ArchiveError::Forbidden(
                "Menimpa symlink saat ekstraksi ditolak demi keamanan.".to_string(),
            ));
        }
        if meta.is_dir() {
            return Err(ArchiveError::BadRequest(
                "Tidak dapat menimpa direktori dengan berkas saat ekstraksi.".to_string(),
            ));
        }
    }

    let mut out = fs::File::create(target_path)
        .map_err(|e| ArchiveError::Internal(format!("Gagal membuat berkas hasil ekstrak: {e}")))?;
    let mut buf = [0u8; COPY_BUF_BYTES];
    let mut written: u64 = 0;

    loop {
        let n = reader.read(&mut buf).map_err(|e| {
            let _ = fs::remove_file(target_path);
            ArchiveError::BadRequest(format!("Gagal membaca data terkompresi arsip: {e}"))
        })?;
        if n == 0 {
            break;
        }
        *total_bytes = total_bytes.saturating_add(n as u64);
        if *total_bytes > max_bytes {
            drop(out);
            let _ = fs::remove_file(target_path);
            return Err(ArchiveError::LimitExceeded(format!(
                "Ukuran total ekstraksi melebihi batas aman {} MiB (perlindungan zip-bomb).",
                max_bytes / (1024 * 1024)
            )));
        }
        out.write_all(&buf[..n]).map_err(|e| {
            ArchiveError::Internal(format!("Gagal menulis berkas hasil ekstrak: {e}"))
        })?;
        written = written.saturating_add(n as u64);
    }

    Ok(written)
}

/// Detects whether every meaningful archive entry sits inside a single top-level folder
/// (for example `dist/index.html`, `dist/assets/app.js`), returning `Some("dist")` if so.
fn detect_single_root(entries: &[Vec<String>]) -> Option<String> {
    let mut root_candidate: Option<&str> = None;
    let mut has_nested = false;

    for segs in entries {
        if segs.is_empty() {
            continue;
        }
        if segs[0] == "__MACOSX" {
            continue;
        }
        match root_candidate {
            None => root_candidate = Some(segs[0].as_str()),
            Some(prev) if prev != segs[0].as_str() => return None,
            _ => {}
        }
        if segs.len() >= 2 {
            has_nested = true;
        }
    }

    if has_nested {
        root_candidate.map(|s| s.to_string())
    } else {
        None
    }
}

/// Extracts a ZIP archive from any `Read + Seek` source into `dest_dir`.
pub fn extract_zip_reader<R: Read + Seek>(
    reader: R,
    dest_dir: &Path,
    fm_root_opt: Option<&Path>,
    strip_single_root: bool,
) -> Result<ExtractSummary, ArchiveError> {
    extract_zip_reader_with_limits(
        reader,
        dest_dir,
        fm_root_opt,
        strip_single_root,
        MAX_ARCHIVE_BYTES,
        MAX_ARCHIVE_ENTRIES,
    )
}

pub fn extract_zip_reader_with_limits<R: Read + Seek>(
    reader: R,
    dest_dir: &Path,
    fm_root_opt: Option<&Path>,
    strip_single_root: bool,
    max_bytes: u64,
    max_entries: usize,
) -> Result<ExtractSummary, ArchiveError> {
    fs::create_dir_all(dest_dir)
        .map_err(|e| ArchiveError::Internal(format!("Gagal menyiapkan folder tujuan: {e}")))?;
    let canonical_dest = fs::canonicalize(dest_dir)
        .map_err(|e| ArchiveError::Internal(format!("Gagal memverifikasi folder tujuan: {e}")))?;

    let mut archive = ZipArchive::new(reader)
        .map_err(|e| ArchiveError::BadRequest(format!("Arsip ZIP tidak valid: {e}")))?;

    if archive.len() > max_entries {
        return Err(ArchiveError::LimitExceeded(format!(
            "Jumlah entri arsip ({}) melebihi batas maksimum {max_entries} entri.",
            archive.len()
        )));
    }

    // Pass 1: Validate every entry BEFORE writing anything to disk
    let mut parsed_paths: Vec<(Vec<String>, bool)> = Vec::with_capacity(archive.len());
    let mut declared_total: u64 = 0;

    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| {
            ArchiveError::BadRequest(format!("Gagal membaca entri ZIP ke-{i}: {e}"))
        })?;
        let raw_name = entry.name().to_string();
        check_zip_entry_mode(entry.unix_mode(), &raw_name)?;
        let is_dir = entry.is_dir() || raw_name.ends_with('/');
        let segs = sanitize_archive_entry_path(&raw_name)?;
        declared_total = declared_total.saturating_add(entry.size());
        if declared_total > max_bytes {
            return Err(ArchiveError::LimitExceeded(format!(
                "Ukuran total arsip melebihi batas aman {} MiB (perlindungan zip-bomb).",
                max_bytes / (1024 * 1024)
            )));
        }
        parsed_paths.push((segs, is_dir));
    }

    let strip_prefix = if strip_single_root {
        let all_segs: Vec<Vec<String>> = parsed_paths.iter().map(|(s, _)| s.clone()).collect();
        detect_single_root(&all_segs)
    } else {
        None
    };

    // Pass 2: Extract entries safely with actual streaming byte cap
    let mut extracted_files = 0usize;
    let mut total_bytes = 0u64;

    for (i, (orig_segs, is_dir)) in parsed_paths.into_iter().enumerate() {
        if orig_segs.is_empty() {
            continue;
        }
        if strip_single_root && orig_segs[0] == "__MACOSX" {
            continue;
        }
        let segs: Vec<String> = if let Some(ref prefix) = strip_prefix {
            if orig_segs.first().map(|s| s.as_str()) == Some(prefix.as_str()) {
                orig_segs[1..].to_vec()
            } else {
                orig_segs
            }
        } else {
            orig_segs
        };

        if segs.is_empty() {
            continue;
        }
        check_dest_sensitive(fm_root_opt, &canonical_dest, &segs)?;

        if is_dir {
            ensure_safe_subdirs(&canonical_dest, &segs)?;
            continue;
        }

        let parent_dir = ensure_safe_subdirs(&canonical_dest, &segs[..segs.len() - 1])?;
        let file_name = segs.last().unwrap();
        let target_path = parent_dir.join(file_name);

        let mut entry = archive.by_index(i).map_err(|e| {
            ArchiveError::BadRequest(format!("Gagal mengekstrak entri ZIP ke-{i}: {e}"))
        })?;
        copy_bounded_to_file(&mut entry, &target_path, &mut total_bytes, max_bytes)?;
        extracted_files += 1;
    }

    Ok(ExtractSummary {
        extracted_files,
        total_bytes,
    })
}

pub fn extract_zip_bytes(
    bytes: &[u8],
    dest_dir: &Path,
    strip_single_root: bool,
) -> Result<ExtractSummary, ArchiveError> {
    extract_zip_reader(Cursor::new(bytes), dest_dir, None, strip_single_root)
}

fn extract_tar_stream<R: Read>(
    reader: R,
    dest_dir: &Path,
    fm_root_opt: Option<&Path>,
    strip_prefix: Option<&str>,
    max_bytes: u64,
    max_entries: usize,
) -> Result<ExtractSummary, ArchiveError> {
    fs::create_dir_all(dest_dir)
        .map_err(|e| ArchiveError::Internal(format!("Gagal menyiapkan folder tujuan: {e}")))?;
    let canonical_dest = fs::canonicalize(dest_dir)
        .map_err(|e| ArchiveError::Internal(format!("Gagal memverifikasi folder tujuan: {e}")))?;

    let mut archive = tar::Archive::new(reader);
    let entries = archive
        .entries()
        .map_err(|e| ArchiveError::BadRequest(format!("Arsip TAR tidak valid: {e}")))?;

    let mut entry_count = 0usize;
    let mut extracted_files = 0usize;
    let mut total_bytes = 0u64;

    for entry_res in entries {
        entry_count += 1;
        if entry_count > max_entries {
            return Err(ArchiveError::LimitExceeded(format!(
                "Jumlah entri arsip TAR melebihi batas maksimum {max_entries} entri."
            )));
        }

        let mut entry = entry_res
            .map_err(|e| ArchiveError::BadRequest(format!("Entri TAR rusak: {e}")))?;
        let etype = entry.header().entry_type();
        let raw_path = entry
            .path()
            .map_err(|e| ArchiveError::BadRequest(format!("Path entri TAR tidak valid: {e}")))?
            .to_string_lossy()
            .to_string();

        if etype.is_symlink()
            || etype.is_hard_link()
            || etype.is_character_special()
            || etype.is_block_special()
            || etype.is_fifo()
        {
            return Err(ArchiveError::Forbidden(format!(
                "Entri TAR symlink/hardlink/khusus ditolak demi keamanan: '{raw_path}'"
            )));
        }

        if !(etype.is_file() || etype.is_dir()) {
            // Skip benign PAX/GNU extended metadata headers already applied by `tar` crate
            continue;
        }

        let orig_segs = sanitize_archive_entry_path(&raw_path)?;
        if orig_segs.is_empty() {
            continue;
        }
        let segs = if let Some(prefix) = strip_prefix {
            if orig_segs.first().map(|s| s.as_str()) == Some(prefix) {
                orig_segs[1..].to_vec()
            } else {
                orig_segs
            }
        } else {
            orig_segs
        };
        if segs.is_empty() {
            continue;
        }

        check_dest_sensitive(fm_root_opt, &canonical_dest, &segs)?;

        if etype.is_dir() {
            ensure_safe_subdirs(&canonical_dest, &segs)?;
            continue;
        }

        let parent_dir = ensure_safe_subdirs(&canonical_dest, &segs[..segs.len() - 1])?;
        let file_name = segs.last().unwrap();
        let target_path = parent_dir.join(file_name);

        copy_bounded_to_file(&mut entry, &target_path, &mut total_bytes, max_bytes)?;
        extracted_files += 1;
    }

    Ok(ExtractSummary {
        extracted_files,
        total_bytes,
    })
}

fn scan_tar_entries_for_validation<R: Read>(
    reader: R,
    max_bytes: u64,
    max_entries: usize,
) -> Result<Vec<Vec<String>>, ArchiveError> {
    let mut archive = tar::Archive::new(reader);
    let entries = archive
        .entries()
        .map_err(|e| ArchiveError::BadRequest(format!("Arsip TAR tidak valid: {e}")))?;

    let mut count = 0usize;
    let mut declared_total = 0u64;
    let mut all_segs = Vec::new();

    for entry_res in entries {
        count += 1;
        if count > max_entries {
            return Err(ArchiveError::LimitExceeded(format!(
                "Jumlah entri arsip TAR melebihi batas maksimum {max_entries} entri."
            )));
        }
        let entry = entry_res
            .map_err(|e| ArchiveError::BadRequest(format!("Entri TAR rusak: {e}")))?;
        let etype = entry.header().entry_type();
        let raw_path = entry
            .path()
            .map_err(|e| ArchiveError::BadRequest(format!("Path entri TAR tidak valid: {e}")))?
            .to_string_lossy()
            .to_string();

        if etype.is_symlink()
            || etype.is_hard_link()
            || etype.is_character_special()
            || etype.is_block_special()
            || etype.is_fifo()
        {
            return Err(ArchiveError::Forbidden(format!(
                "Entri TAR symlink/hardlink/khusus ditolak demi keamanan: '{raw_path}'"
            )));
        }

        if !(etype.is_file() || etype.is_dir()) {
            continue;
        }

        let segs = sanitize_archive_entry_path(&raw_path)?;
        declared_total = declared_total.saturating_add(entry.size());
        if declared_total > max_bytes {
            return Err(ArchiveError::LimitExceeded(format!(
                "Ukuran total arsip melebihi batas aman {} MiB.",
                max_bytes / (1024 * 1024)
            )));
        }
        all_segs.push(segs);
    }

    Ok(all_segs)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    TarGz,
    Tar,
}

pub fn detect_archive_format(path: &Path) -> Option<ArchiveFormat> {
    let lower = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if lower.ends_with(".zip") {
        Some(ArchiveFormat::Zip)
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        Some(ArchiveFormat::TarGz)
    } else if lower.ends_with(".tar") {
        Some(ArchiveFormat::Tar)
    } else {
        None
    }
}

pub fn extract_archive_file(
    archive_path: &Path,
    dest_dir: &Path,
    fm_root_opt: Option<&Path>,
    strip_single_root: bool,
) -> Result<ExtractSummary, ArchiveError> {
    let fmt = detect_archive_format(archive_path).ok_or_else(|| {
        ArchiveError::BadRequest(
            "Format arsip tidak didukung. Gunakan .zip, .tar.gz, .tgz, atau .tar.".to_string(),
        )
    })?;

    match fmt {
        ArchiveFormat::Zip => {
            let file = fs::File::open(archive_path).map_err(|e| {
                ArchiveError::Internal(format!("Gagal membuka arsip ZIP: {e}"))
            })?;
            extract_zip_reader(file, dest_dir, fm_root_opt, strip_single_root)
        }
        ArchiveFormat::TarGz => {
            let f1 = fs::File::open(archive_path).map_err(|e| {
                ArchiveError::Internal(format!("Gagal membuka arsip TAR.GZ: {e}"))
            })?;
            let all_segs = scan_tar_entries_for_validation(
                GzDecoder::new(f1),
                MAX_ARCHIVE_BYTES,
                MAX_ARCHIVE_ENTRIES,
            )?;
            let strip_prefix = if strip_single_root {
                detect_single_root(&all_segs)
            } else {
                None
            };
            let f2 = fs::File::open(archive_path).map_err(|e| {
                ArchiveError::Internal(format!("Gagal membuka ulang arsip TAR.GZ: {e}"))
            })?;
            extract_tar_stream(
                GzDecoder::new(f2),
                dest_dir,
                fm_root_opt,
                strip_prefix.as_deref(),
                MAX_ARCHIVE_BYTES,
                MAX_ARCHIVE_ENTRIES,
            )
        }
        ArchiveFormat::Tar => {
            let f1 = fs::File::open(archive_path).map_err(|e| {
                ArchiveError::Internal(format!("Gagal membuka arsip TAR: {e}"))
            })?;
            let all_segs = scan_tar_entries_for_validation(
                f1,
                MAX_ARCHIVE_BYTES,
                MAX_ARCHIVE_ENTRIES,
            )?;
            let strip_prefix = if strip_single_root {
                detect_single_root(&all_segs)
            } else {
                None
            };
            let f2 = fs::File::open(archive_path).map_err(|e| {
                ArchiveError::Internal(format!("Gagal membuka ulang arsip TAR: {e}"))
            })?;
            extract_tar_stream(
                f2,
                dest_dir,
                fm_root_opt,
                strip_prefix.as_deref(),
                MAX_ARCHIVE_BYTES,
                MAX_ARCHIVE_ENTRIES,
            )
        }
    }
}

/// Creates a pure-Rust deflated ZIP archive atomically at `dest_zip` from `(archive_rel, abs_path)` items.
pub fn create_zip_archive(
    canonical_root: &Path,
    items: &[(String, PathBuf)],
    dest_zip: &Path,
) -> Result<(u64, usize), ArchiveError> {
    let dest_parent = dest_zip.parent().ok_or_else(|| {
        ArchiveError::Internal("Direktori tujuan arsip ZIP tidak valid.".to_string())
    })?;
    let tmp = NamedTempFile::new_in(dest_parent).map_err(|e| {
        ArchiveError::Internal(format!("Gagal membuat berkas sementara ZIP: {e}"))
    })?;

    let mut file_count = 0usize;
    let mut entry_count = 0usize;
    let mut total_input_bytes = 0u64;

    {
        let mut writer = ZipWriter::new(tmp.as_file());
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        for (archive_name, abs_path) in items {
            add_path_to_zip(
                &mut writer,
                opts,
                canonical_root,
                abs_path,
                archive_name,
                &mut file_count,
                &mut entry_count,
                &mut total_input_bytes,
                0,
            )?;
        }

        writer.finish().map_err(|e| {
            ArchiveError::Internal(format!("Gagal menyelesaikan penulisan ZIP: {e}"))
        })?;
    }

    tmp.as_file()
        .sync_all()
        .map_err(|e| ArchiveError::Internal(format!("Gagal menyinkronkan ZIP ke disk: {e}")))?;

    let size_bytes = fs::metadata(tmp.path()).map(|m| m.len()).unwrap_or(0);
    tmp.persist(dest_zip).map_err(|e| {
        ArchiveError::Internal(format!("Gagal menyimpan berkas ZIP secara atomik: {e}"))
    })?;

    Ok((size_bytes, file_count))
}

#[allow(clippy::too_many_arguments)]
fn add_path_to_zip<W: Write + Seek>(
    writer: &mut ZipWriter<W>,
    opts: SimpleFileOptions,
    canonical_root: &Path,
    abs_path: &Path,
    archive_rel: &str,
    file_count: &mut usize,
    entry_count: &mut usize,
    total_input_bytes: &mut u64,
    depth: usize,
) -> Result<(), ArchiveError> {
    if depth > 32 {
        return Err(ArchiveError::LimitExceeded(
            "Kedalaman folder melebihi batas maksimum saat kompresi.".to_string(),
        ));
    }
    let sym_meta = fs::symlink_metadata(abs_path)
        .map_err(|e| ArchiveError::Internal(format!("Gagal membaca metadata sumber: {e}")))?;
    if sym_meta.file_type().is_symlink() {
        return Err(ArchiveError::Forbidden(format!(
            "Symlink tidak dapat dikompresi demi keamanan: '{archive_rel}'"
        )));
    }
    let canon = fs::canonicalize(abs_path)
        .map_err(|e| ArchiveError::Internal(format!("Gagal memverifikasi path sumber: {e}")))?;
    if !canon.starts_with(canonical_root) {
        return Err(ArchiveError::Forbidden(
            "Akses keluar dari direktori root ditolak saat kompresi.".to_string(),
        ));
    }
    let root_rel = rel_from_root(canonical_root, &canon);
    if is_sensitive_rel_path(&root_rel) {
        return Err(ArchiveError::Forbidden(format!(
            "Berkas sensitif tidak boleh dikompresi: '{root_rel}'"
        )));
    }

    *entry_count += 1;
    if *entry_count > MAX_ARCHIVE_ENTRIES {
        return Err(ArchiveError::LimitExceeded(format!(
            "Jumlah berkas melebihi batas maksimum {MAX_ARCHIVE_ENTRIES} entri untuk kompresi."
        )));
    }

    if canon.is_dir() {
        let dir_name = if archive_rel.ends_with('/') {
            archive_rel.to_string()
        } else {
            format!("{archive_rel}/")
        };
        writer
            .add_directory(&dir_name, opts)
            .map_err(|e| ArchiveError::Internal(format!("Gagal menambahkan folder ke ZIP: {e}")))?;

        let mut children: Vec<PathBuf> = fs::read_dir(&canon)
            .map_err(|e| ArchiveError::Internal(format!("Gagal membaca direktori: {e}")))?
            .flatten()
            .map(|e| e.path())
            .collect();
        children.sort();

        for child in children {
            let child_name = child
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if child_name.is_empty() {
                continue;
            }
            let child_rel = format!("{}/{}", archive_rel.trim_end_matches('/'), child_name);
            add_path_to_zip(
                writer,
                opts,
                canonical_root,
                &child,
                &child_rel,
                file_count,
                entry_count,
                total_input_bytes,
                depth + 1,
            )?;
        }
        return Ok(());
    }

    writer
        .start_file(archive_rel, opts)
        .map_err(|e| ArchiveError::Internal(format!("Gagal menambahkan berkas ke ZIP: {e}")))?;

    let mut f = fs::File::open(&canon)
        .map_err(|e| ArchiveError::Internal(format!("Gagal membuka berkas '{archive_rel}': {e}")))?;
    let mut buf = [0u8; COPY_BUF_BYTES];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| ArchiveError::Internal(format!("Gagal membaca '{archive_rel}': {e}")))?;
        if n == 0 {
            break;
        }
        *total_input_bytes = total_input_bytes.saturating_add(n as u64);
        if *total_input_bytes > MAX_ARCHIVE_BYTES {
            return Err(ArchiveError::LimitExceeded(format!(
                "Ukuran total kompresi melebihi batas maksimum {} MiB.",
                MAX_ARCHIVE_BYTES / (1024 * 1024)
            )));
        }
        writer
            .write_all(&buf[..n])
            .map_err(|e| ArchiveError::Internal(format!("Gagal menulis ke ZIP: {e}")))?;
    }
    *file_count += 1;
    Ok(())
}

/// Inspects entries inside a `.tar.gz`, `.tgz`, `.tar`, or `.zip` file, capped at `max_entries`.
pub fn inspect_archive_file(
    archive_path: &Path,
    max_entries: usize,
) -> Result<InspectSummary, ArchiveError> {
    let meta = fs::metadata(archive_path)
        .map_err(|e| ArchiveError::Internal(format!("Gagal membaca metadata arsip: {e}")))?;
    let size_bytes = meta.len();
    let fmt = detect_archive_format(archive_path).ok_or_else(|| {
        ArchiveError::BadRequest(
            "Format arsip tidak didukung untuk inspeksi (.tar.gz, .tgz, .tar, .zip).".to_string(),
        )
    })?;

    match fmt {
        ArchiveFormat::Zip => {
            let file = fs::File::open(archive_path)
                .map_err(|e| ArchiveError::Internal(format!("Gagal membuka arsip ZIP: {e}")))?;
            let mut archive = ZipArchive::new(file)
                .map_err(|e| ArchiveError::BadRequest(format!("Arsip ZIP tidak valid: {e}")))?;
            let total_entries = archive.len();
            let take = total_entries.min(max_entries);
            let mut entries = Vec::with_capacity(take);
            for i in 0..take {
                let item = archive.by_index(i).map_err(|e| {
                    ArchiveError::BadRequest(format!("Gagal membaca entri ZIP ke-{i}: {e}"))
                })?;
                let raw_name = item.name().to_string();
                let is_dir = item.is_dir() || raw_name.ends_with('/');
                entries.push(ArchiveEntryInfo {
                    path: raw_name,
                    size_bytes: if is_dir { 0 } else { item.size() },
                    is_dir,
                });
            }
            Ok(InspectSummary {
                size_bytes,
                total_entries,
                truncated: total_entries > max_entries,
                entries,
            })
        }
        ArchiveFormat::TarGz => {
            let file = fs::File::open(archive_path)
                .map_err(|e| ArchiveError::Internal(format!("Gagal membuka arsip TAR.GZ: {e}")))?;
            inspect_tar_reader(GzDecoder::new(file), size_bytes, max_entries)
        }
        ArchiveFormat::Tar => {
            let file = fs::File::open(archive_path)
                .map_err(|e| ArchiveError::Internal(format!("Gagal membuka arsip TAR: {e}")))?;
            inspect_tar_reader(file, size_bytes, max_entries)
        }
    }
}

fn inspect_tar_reader<R: Read>(
    reader: R,
    size_bytes: u64,
    max_entries: usize,
) -> Result<InspectSummary, ArchiveError> {
    let mut archive = tar::Archive::new(reader);
    let tar_entries = archive
        .entries()
        .map_err(|e| ArchiveError::BadRequest(format!("Arsip TAR tidak valid: {e}")))?;

    let mut total_entries = 0usize;
    let mut entries = Vec::with_capacity(max_entries.min(64));
    let mut truncated = false;

    for entry_res in tar_entries {
        let entry = entry_res
            .map_err(|e| ArchiveError::BadRequest(format!("Entri TAR rusak: {e}")))?;
        let etype = entry.header().entry_type();
        if !(etype.is_file() || etype.is_dir()) {
            continue;
        }
        total_entries += 1;
        if entries.len() < max_entries {
            let p = entry
                .path()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            let is_dir = etype.is_dir();
            entries.push(ArchiveEntryInfo {
                path: p,
                size_bytes: if is_dir { 0 } else { entry.size() },
                is_dir,
            });
        } else {
            truncated = true;
            // Safety cap on scanning extremely huge tars
            if total_entries >= 10_000 {
                break;
            }
        }
    }

    Ok(InspectSummary {
        size_bytes,
        total_entries,
        truncated,
        entries,
    })
}

/// Generates a genuine valid `.tar.gz` archive in memory for demo backup downloads.
pub fn build_demo_backup_tar_gz(filename: &str) -> Result<Vec<u8>, ArchiveError> {
    let encoder = GzEncoder::new(Vec::new(), Compression::default());
    let mut tar_builder = tar::Builder::new(encoder);

    let files: &[(&str, String)] = &[
        (
            "9router/db.sqlite",
            format!("-- POCO F4 Demo Snapshot ({filename}) 9Router SQLite placeholder\n"),
        ),
        (
            "vaultwarden/db.sqlite3",
            "-- POCO F4 Demo Vaultwarden SQLite placeholder\n".to_string(),
        ),
        (
            "n8n/database.sqlite",
            "-- POCO F4 Demo n8n SQLite placeholder\n".to_string(),
        ),
        (
            "adguard/AdGuardHome.yaml",
            "http:\n  address: 127.0.0.1:3080\ndns:\n  bind_hosts:\n    - 0.0.0.0\n  port: 53\n"
                .to_string(),
        ),
        (
            ".hermes/config.yaml",
            "model:\n  provider: openai-compatible\n  base_url: http://127.0.0.1:20128/v1\n"
                .to_string(),
        ),
    ];

    for (path, content) in files {
        let data = content.as_bytes();
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tar_builder
            .append_data(&mut header, path, data)
            .map_err(|e| ArchiveError::Internal(format!("Gagal membangun demo tar.gz: {e}")))?;
    }

    let encoder = tar_builder
        .into_inner()
        .map_err(|e| ArchiveError::Internal(format!("Gagal menyelesaikan demo tar: {e}")))?;
    encoder
        .finish()
        .map_err(|e| ArchiveError::Internal(format!("Gagal mengompresi demo tar.gz: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut cur = Cursor::new(Vec::new());
        {
            let mut w = ZipWriter::new(&mut cur);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            for (name, data) in entries {
                if name.ends_with('/') {
                    w.add_directory(*name, opts).unwrap();
                } else {
                    w.start_file(*name, opts).unwrap();
                    w.write_all(data).unwrap();
                }
            }
            w.finish().unwrap();
        }
        cur.into_inner()
    }

    #[test]
    fn test_zip_slip_and_sensitive_entries_rejected() {
        let dest = tempfile::tempdir().unwrap();

        for bad_name in [
            "../evil.txt",
            "sub/../../escape.txt",
            "/etc/passwd",
            "a\\..\\b.txt",
            ".ssh/authorized_keys",
            ".config/poco-panel.env",
        ] {
            let z = make_zip_bytes(&[(bad_name, b"pwn")]);
            let res = extract_zip_bytes(&z, dest.path(), false);
            assert!(res.is_err(), "expected rejection for entry '{bad_name}'");
        }
    }

    #[test]
    fn test_zip_strip_single_root_flattens_dist() {
        let dest = tempfile::tempdir().unwrap();
        let z = make_zip_bytes(&[
            ("dist/", b""),
            ("dist/index.html", b"<h1>Hello</h1>"),
            ("dist/assets/app.js", b"console.log(1)"),
        ]);
        let summary = extract_zip_bytes(&z, dest.path(), true).unwrap();
        assert_eq!(summary.extracted_files, 2);
        assert!(dest.path().join("index.html").is_file());
        assert!(dest.path().join("assets/app.js").is_file());
        assert!(!dest.path().join("dist").exists());
    }

    #[test]
    fn test_zip_bomb_byte_and_entry_limits_enforced() {
        let dest = tempfile::tempdir().unwrap();
        let payload = vec![b'A'; 4096];
        let z = make_zip_bytes(&[("big.txt", &payload)]);

        // Exceeds tight 1024-byte cap
        let err = extract_zip_reader_with_limits(
            Cursor::new(&z),
            dest.path(),
            None,
            false,
            1024,
            100,
        )
        .unwrap_err();
        assert!(matches!(err, ArchiveError::LimitExceeded(_)));

        // Exceeds entry cap
        let z2 = make_zip_bytes(&[("a.txt", b"1"), ("b.txt", b"2"), ("c.txt", b"3")]);
        let err2 = extract_zip_reader_with_limits(
            Cursor::new(&z2),
            dest.path(),
            None,
            false,
            1024 * 1024,
            2,
        )
        .unwrap_err();
        assert!(matches!(err2, ArchiveError::LimitExceeded(_)));
    }

    #[test]
    fn test_demo_backup_tar_gz_is_valid_and_inspectable() {
        let td = tempfile::tempdir().unwrap();
        let bytes = build_demo_backup_tar_gz("poco-homeserver-demo.tar.gz").unwrap();
        assert!(bytes.starts_with(&[0x1f, 0x8b]));
        let p = td.path().join("poco-homeserver-demo.tar.gz");
        fs::write(&p, &bytes).unwrap();

        let inspected = inspect_archive_file(&p, MAX_INSPECT_ENTRIES).unwrap();
        assert_eq!(inspected.total_entries, 5);
        assert!(!inspected.truncated);
        assert!(inspected.entries.iter().any(|e| e.path == "9router/db.sqlite"));
        assert!(inspected
            .entries
            .iter()
            .any(|e| e.path == "vaultwarden/db.sqlite3"));
    }

    #[test]
    fn test_tar_symlink_rejected() {
        let td = tempfile::tempdir().unwrap();
        let tar_path = td.path().join("evil.tar");
        {
            let f = fs::File::create(&tar_path).unwrap();
            let mut builder = tar::Builder::new(f);
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Symlink);
            header.set_size(0);
            header.set_mode(0o777);
            builder.append_link(&mut header, "link", "/etc/passwd").unwrap();
            builder.finish().unwrap();
        }
        let dest = td.path().join("out");
        let err = extract_archive_file(&tar_path, &dest, None, false).unwrap_err();
        assert!(matches!(err, ArchiveError::Forbidden(_)));
    }
}
