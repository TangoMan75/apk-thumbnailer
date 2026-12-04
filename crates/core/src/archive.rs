//! Bounded access to ZIP archives (APKs and Android bundles).

use std::fs::File;
use std::io::Read;
use std::path::Path;

use zip::ZipArchive;

use crate::error::{Error, Result};

pub type Archive = ZipArchive<File>;

/// Open an APK or bundle.
pub fn open(path: &Path) -> Result<Archive> {
    let file = File::open(path)?;
    Ok(ZipArchive::new(file)?)
}

/// Read one member, refusing entries larger than `limit` bytes. The limit is
/// enforced both on the declared size and on the actual number of bytes read.
pub fn read_member(archive: &mut Archive, name: &str, limit: u64) -> Result<Vec<u8>> {
    let mut entry = archive.by_name(name)?;
    if entry.size() > limit {
        return Err(Error::MemberTooLarge(name.to_owned()));
    }
    let mut data = Vec::with_capacity(entry.size().min(limit) as usize);
    entry
        .by_ref()
        .take(limit.saturating_add(1))
        .read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(Error::MemberTooLarge(name.to_owned()));
    }
    Ok(data)
}

/// Read a member by opening the archive from scratch (mirrors the legacy
/// helper and keeps call sites simple).
pub fn read_entry(path: &Path, entry: &str, limit: u64) -> Result<Vec<u8>> {
    let mut archive = open(path)?;
    read_member(&mut archive, entry, limit)
}

/// Read just the first bytes of a member and identify the format.
pub fn sniff_entry(path: &Path, entry: &str) -> Result<Option<&'static str>> {
    let mut archive = open(path)?;
    let mut file = archive.by_name(entry)?;
    let mut header = [0u8; 16];
    let read = file.read(&mut header)?;
    Ok(sniff_bytes(&header[..read]))
}

/// Identify an image or Android binary XML from its magic bytes.
pub fn sniff_bytes(data: &[u8]) -> Option<&'static str> {
    if data.len() >= 4 && data[..4] == [0x89, b'P', b'N', b'G'] {
        return Some("png");
    }
    if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        return Some("webp");
    }
    if data.len() >= 3 && data[..3] == [0xff, 0xd8, 0xff] {
        return Some("jpeg");
    }
    if data.len() >= 3 && data[..3] == [0x03, 0x00, 0x08] {
        return Some("xml");
    }
    None
}

/// Size of a member without extracting it.
pub fn entry_size(archive: &mut Archive, name: &str) -> Result<u64> {
    Ok(archive.by_name(name)?.size())
}

/// All non-directory entry names.
pub fn names(archive: &Archive) -> Vec<String> {
    archive
        .file_names()
        .filter_map(|name| name.ok())
        .map(|name| name.into_owned())
        .filter(|name| !name.ends_with('/'))
        .collect()
}

/// Read a JSON metadata member with the shared metadata cap.
pub fn read_metadata(archive: &mut Archive, name: &str) -> Result<Vec<u8>> {
    read_member(archive, name, crate::MAX_METADATA_BYTES)
}

/// Read an image member with the shared image cap.
pub fn read_image_member(archive: &mut Archive, name: &str) -> Result<Vec<u8>> {
    read_member(archive, name, crate::MAX_IMAGE_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn archive(entries: &[(&str, &[u8])]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.zip");
        let file = File::create(&path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        for (name, data) in entries {
            zip.start_file::<_, ()>(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
        (dir, path)
    }

    #[test]
    fn read_member_enforces_limit() {
        let (_dir, path) = archive(&[("big.bin", &[b'x'; 64])]);
        let mut zip = open(&path).unwrap();
        let error = read_member(&mut zip, "big.bin", 16).unwrap_err();
        assert!(matches!(error, Error::MemberTooLarge(_)));
    }

    #[test]
    fn read_member_returns_data_below_limit() {
        let (_dir, path) = archive(&[("small.bin", b"hello")]);
        let mut zip = open(&path).unwrap();
        assert_eq!(read_member(&mut zip, "small.bin", 16).unwrap(), b"hello");
    }

    #[test]
    fn sniff_bytes_recognises_formats() {
        assert_eq!(sniff_bytes(b"\x89PNG\r\n\x1a\n"), Some("png"));
        assert_eq!(sniff_bytes(b"RIFFxxxxWEBP"), Some("webp"));
        assert_eq!(sniff_bytes(b"\xff\xd8\xff\xe0"), Some("jpeg"));
        assert_eq!(sniff_bytes(b"\x03\x00\x08\x00"), Some("xml"));
        assert_eq!(sniff_bytes(b"nope"), None);
    }

    #[test]
    fn names_skips_directories() {
        let (_dir, path) = archive(&[("a.txt", b"a"), ("dir/", b"")]);
        let zip = open(&path).unwrap();
        assert_eq!(names(&zip), vec!["a.txt".to_string()]);
    }
}
