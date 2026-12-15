//! A `.workext` package: a gzip-compressed tar archive with a `manifest.json` at its root
//! (work-extension-sdk, docs/packaging.md). Reading one never writes to disk and never calls
//! `Archive::unpack`: every entry is looked at, and only plain files and folders are accepted.

use std::collections::BTreeMap;
use std::io::Read;

use flate2::read::GzDecoder;
use tar::{Archive, EntryType};

use super::{
    invalid,
    manifest::{valid_path, Manifest},
    ExtError,
};

const MAX_UNPACKED: u64 = 200 * 1024 * 1024;
const MAX_ENTRIES: usize = 5000;

pub struct Inspected {
    pub manifest: Manifest,
    /// The manifest exactly as it was in the package.
    pub manifest_json: serde_json::Value,
}

/// `./ui/a.html` is `ui/a.html`; the archive's root entry (`./`) is nothing.
fn normalise(raw: &[u8]) -> Result<Option<String>, ExtError> {
    let s = std::str::from_utf8(raw).map_err(|_| invalid("a path in the package is not text"))?;
    let s = s.strip_prefix("./").unwrap_or(s);
    let s = s.strip_suffix('/').unwrap_or(s);
    if s.is_empty() || s == "." {
        return Ok(None);
    }
    if !valid_path(s) {
        return Err(invalid(format!(
            "`{s}` is not an allowed path inside a package"
        )));
    }
    Ok(Some(s.to_owned()))
}

pub fn inspect(bytes: &[u8]) -> Result<Inspected, ExtError> {
    // The decompressor is capped, so a small archive cannot expand without limit.
    let gz = GzDecoder::new(bytes).take(MAX_UNPACKED + 1);
    let mut archive = Archive::new(gz);
    let too_big = || invalid("the package is larger than 200 MiB unpacked");
    let broken = |e: std::io::Error| invalid(format!("the package is not a valid archive: {e}"));

    let mut files: BTreeMap<String, u64> = BTreeMap::new();
    let mut dirs: Vec<String> = Vec::new();
    let mut manifest_bytes: Option<Vec<u8>> = None;
    let mut total = 0u64;
    let mut count = 0usize;

    for entry in archive.entries().map_err(broken)? {
        let mut entry = entry.map_err(|e| {
            // The cap ends the stream early; that reads as a damaged archive.
            if e.kind() == std::io::ErrorKind::UnexpectedEof {
                too_big()
            } else {
                broken(e)
            }
        })?;
        count += 1;
        if count > MAX_ENTRIES {
            return Err(invalid("the package has more than 5000 entries"));
        }
        let kind = entry.header().entry_type();
        match kind {
            // Extended headers carry attributes for the next entry (macOS adds them); they are no content.
            EntryType::XHeader | EntryType::XGlobalHeader => continue,
            EntryType::Regular | EntryType::Directory => {}
            _ => return Err(invalid("the package contains something that is not a plain file or folder (a link or device)")),
        }
        let Some(path) = normalise(&entry.path_bytes())? else {
            continue;
        };
        if kind == EntryType::Directory {
            dirs.push(path);
            continue;
        }
        let size = entry.header().size().map_err(broken)?;
        total += size;
        if total > MAX_UNPACKED {
            return Err(too_big());
        }
        if files.contains_key(&path) || dirs.contains(&path) {
            return Err(invalid(format!("`{path}` appears twice in the package")));
        }
        if path == "manifest.json" {
            if size > 256 * 1024 {
                return Err(invalid("manifest.json is larger than 256 KiB"));
            }
            let mut buf = Vec::with_capacity(size as usize);
            entry.read_to_end(&mut buf).map_err(broken)?;
            manifest_bytes = Some(buf);
        }
        files.insert(path, size);
    }

    let manifest_bytes =
        manifest_bytes.ok_or_else(|| invalid("the package has no manifest.json at its root"))?;
    let manifest = Manifest::parse(&manifest_bytes)?;
    for p in manifest.referenced_paths() {
        if !files.contains_key(p) {
            return Err(invalid(format!(
                "the manifest names `{p}`, which is not in the package"
            )));
        }
    }
    let manifest_json =
        serde_json::from_slice(&manifest_bytes).map_err(|e| invalid(e.to_string()))?;
    Ok(Inspected {
        manifest,
        manifest_json,
    })
}
