//! The installers accept a fixed order and no extra archive members.
use super::Target;
use anyhow::{Result, ensure};
use flate2::{Compression, GzBuilder, read::GzDecoder};
use std::io::{Cursor, Read, Write};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

pub const GUIDE_EN: &str = "README.md";
pub const GUIDE_JA: &str = "README-ja.md";
pub const NOTICES: &str = "THIRD-PARTY-NOTICES.txt";
const MAX_ENTRY: u64 = 16 * 1024 * 1024;
const MODES: [u32; 4] = [0o755, 0o644, 0o644, 0o644];

fn names(target: Target) -> [&'static str; 4] {
    [target.exe, GUIDE_EN, GUIDE_JA, NOTICES]
}

pub fn pack(target: Target, data: [&[u8]; 4]) -> Result<Vec<u8>> {
    let names = names(target);
    let bytes = if target.windows() {
        ensure!(
            data.iter().all(|d| d.len() <= MAX_ENTRY as usize),
            "Windows entry exceeds installer limit"
        );
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(9))
            .last_modified_time(zip::DateTime::default());
        for (name, bytes) in names.into_iter().zip(data) {
            archive.start_file(name, options)?;
            archive.write_all(bytes)?;
        }
        let mut bytes = archive.finish()?.into_inner();
        // zip-rs writes Unix permissions. The released ZIP format requires a
        // DOS creator and just the archive bit, stored only in the central header.
        let mut parsed = ZipArchive::new(Cursor::new(&bytes))?;
        let mut offsets = vec![];
        for i in 0..parsed.len() {
            offsets.push(parsed.by_index_raw(i)?.central_header_start() as usize);
        }
        for start in offsets {
            ensure!(
                bytes
                    .get(start..start + 46)
                    .is_some_and(|h| h.starts_with(b"PK\x01\x02")),
                "ZIP central header"
            );
            bytes[start + 5] = 0;
            bytes[start + 38..start + 42].copy_from_slice(&0x20u32.to_le_bytes());
        }
        bytes
    } else {
        let stream = GzBuilder::new()
            .mtime(0)
            .write(Vec::new(), Compression::best());
        let mut tar = tar::Builder::new(stream);
        for ((name, bytes), mode) in names.into_iter().zip(data).zip(MODES) {
            let mut header = tar::Header::new_ustar();
            header.set_mode(mode);
            header.set_entry_type(tar::EntryType::Regular);
            header.set_uid(0);
            header.set_gid(0);
            header.set_mtime(0);
            header.set_size(bytes.len() as u64);
            tar.append_data(&mut header, name, bytes)?;
        }
        tar.into_inner()?.finish()?
    };
    let decoded = unpack(target, &bytes)?;
    ensure!(
        decoded.each_ref().map(Vec::as_slice) == data,
        "packaging changed file contents"
    );
    Ok(bytes)
}

pub fn unpack(target: Target, bytes: &[u8]) -> Result<[Vec<u8>; 4]> {
    let names = names(target);
    let mut result = std::array::from_fn(|_| Vec::new());
    if target.windows() {
        let mut archive = ZipArchive::new(Cursor::new(bytes))?;
        ensure!(
            archive.len() == names.len() && archive.offset() == 0 && archive.comment().is_empty(),
            "unexpected Windows archive layout"
        );
        let mut local = 0;
        let mut central = archive.central_directory_start() as usize;
        for (i, (name, out)) in names.into_iter().zip(&mut result).enumerate() {
            let mut file = archive.by_index(i)?;
            ensure!(
                file.name_raw() == name.as_bytes() && file.is_file() && file.size() <= MAX_ENTRY,
                "unexpected Windows archive layout"
            );
            ensure!(
                file.central_header_start() == central as u64
                    && file.header_start() == local as u64
                    && bytes.get(central + 38..central + 42) == Some(&0x20u32.to_le_bytes()[..])
                    && bytes.get(central + 5) == Some(&0)
                    && file.extra_data().unwrap_or_default().is_empty()
                    && file.comment().is_empty()
                    && file.data_start() == (local + 30 + name.len()) as u64
                    && bytes.get(local + 30..local + 30 + name.len()) == Some(name.as_bytes())
                    && bytes.get(local + 4..local + 30) == bytes.get(central + 6..central + 32),
                "unexpected ZIP metadata"
            );
            local = usize::try_from(
                file.data_start()
                    .checked_add(file.compressed_size())
                    .filter(|&n| n <= bytes.len() as u64)
                    .ok_or_else(|| anyhow::anyhow!("invalid compressed size"))?,
            )?;
            central += 46 + name.len();
            file.by_ref().take(MAX_ENTRY + 1).read_to_end(out)?;
            ensure!(out.len() as u64 == file.size(), "invalid ZIP entry size");
        }
        ensure!(
            local as u64 == archive.central_directory_start()
                && central + 22 == bytes.len()
                && bytes[central..].starts_with(b"PK\x05\x06\x00\x00\x00\x00\x04\x00\x04\x00"),
            "unexpected ZIP directory"
        );
    } else {
        let mut tar = tar::Archive::new(GzDecoder::new(bytes));
        let mut entries = tar.entries()?.raw(true);
        for ((name, mode), out) in names.into_iter().zip(MODES).zip(&mut result) {
            let mut file = entries
                .next()
                .ok_or_else(|| anyhow::anyhow!("incomplete tar archive"))??;
            let h = file.header();
            ensure!(
                h.path_bytes() == name.as_bytes()
                    && h.entry_type().is_file()
                    && h.as_ustar().is_some()
                    && h.uid()? == 0
                    && h.gid()? == 0
                    && h.mode()? == mode
                    && h.link_name_bytes().is_none()
                    && h.username_bytes().unwrap_or_default().is_empty()
                    && h.groupname_bytes().unwrap_or_default().is_empty(),
                "unexpected tar metadata"
            );
            let size = h.size()?;
            ensure!(size <= 64 * 1024 * 1024, "tar entry too large");
            file.read_to_end(out)?;
            ensure!(out.len() as u64 == size, "invalid tar entry size");
        }
        ensure!(entries.next().is_none(), "extra tar entry");
        // Consume padding and verify the gzip checksum too.
        let mut padding = vec![];
        tar.into_inner().take(10241).read_to_end(&mut padding)?;
        ensure!(
            padding.len() <= 10240 && padding.iter().all(|&b| b == 0),
            "invalid tar padding"
        );
    }
    Ok(result)
}
