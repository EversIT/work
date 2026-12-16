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
    // Pictures are shown to administrators: each is small. What they really are is checked when one is
    // served, by its first bytes.
    for p in manifest.screenshot_paths().chain(manifest.icon.as_deref()) {
        if files
            .get(p)
            .is_some_and(|&n| n > super::manifest::MAX_IMAGE_BYTES)
        {
            return Err(invalid(format!("`{p}` is larger than 2 MiB")));
        }
    }
    let manifest_json =
        serde_json::from_slice(&manifest_bytes).map_err(|e| invalid(e.to_string()))?;
    Ok(Inspected {
        manifest,
        manifest_json,
    })
}

/// The kinds of file an app's page may load, by extension. Anything else in a package (the manifest,
/// WASM modules, source files) is never served.
pub fn content_type(path: &str) -> Option<&'static str> {
    let ext = path.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        _ => return None,
    })
}

const MAX_UI_FILE: u64 = 5 * 1024 * 1024;
const MAX_UI_TOTAL: u64 = 25 * 1024 * 1024;

/// The files of a package that a page may load, by path. Read the same careful way as `inspect`
/// (nothing is unpacked, links and odd paths are refused), keeping only the servable kinds and
/// refusing a package whose pages would be larger than 25 MiB.
pub fn ui_files(bytes: &[u8]) -> Result<BTreeMap<String, (&'static str, bytes::Bytes)>, ExtError> {
    let gz = GzDecoder::new(bytes).take(MAX_UNPACKED + 1);
    let mut archive = Archive::new(gz);
    let broken = |e: std::io::Error| invalid(format!("the package is not a valid archive: {e}"));
    let mut out = BTreeMap::new();
    let mut kept = 0u64;
    let mut total = 0u64;
    for (count, entry) in archive.entries().map_err(broken)?.enumerate() {
        let mut entry = entry.map_err(broken)?;
        if count >= MAX_ENTRIES {
            return Err(invalid("the package has more than 5000 entries"));
        }
        match entry.header().entry_type() {
            EntryType::XHeader | EntryType::XGlobalHeader | EntryType::Directory => continue,
            EntryType::Regular => {}
            _ => {
                return Err(invalid(
                    "the package contains something that is not a plain file or folder",
                ))
            }
        }
        let Some(path) = normalise(&entry.path_bytes())? else {
            continue;
        };
        let size = entry.header().size().map_err(broken)?;
        total += size;
        if total > MAX_UNPACKED {
            return Err(invalid("the package is larger than 200 MiB unpacked"));
        }
        let Some(kind) = content_type(&path) else {
            continue;
        };
        if path == "manifest.json" || size > MAX_UI_FILE {
            continue;
        }
        kept += size;
        if kept > MAX_UI_TOTAL {
            return Err(invalid("the pages of the package are larger than 25 MiB"));
        }
        let mut buf = Vec::with_capacity(size as usize);
        entry.read_to_end(&mut buf).map_err(broken)?;
        out.insert(path, (kind, bytes::Bytes::from(buf)));
    }
    Ok(out)
}

/// One file of a package, read the same careful way as `inspect`: nothing is unpacked, links and odd
/// paths are refused. `None` if the package has no such file; an error if it is larger than `max`.
pub fn read_file(bytes: &[u8], wanted: &str, max: u64) -> Result<Option<Vec<u8>>, ExtError> {
    let gz = GzDecoder::new(bytes).take(MAX_UNPACKED + 1);
    let mut archive = Archive::new(gz);
    let broken = |e: std::io::Error| invalid(format!("the package is not a valid archive: {e}"));
    for (count, entry) in archive.entries().map_err(broken)?.enumerate() {
        let mut entry = entry.map_err(broken)?;
        if count >= MAX_ENTRIES {
            return Err(invalid("the package has more than 5000 entries"));
        }
        match entry.header().entry_type() {
            EntryType::XHeader | EntryType::XGlobalHeader | EntryType::Directory => continue,
            EntryType::Regular => {}
            _ => {
                return Err(invalid(
                    "the package contains something that is not a plain file or folder",
                ))
            }
        }
        let Some(path) = normalise(&entry.path_bytes())? else {
            continue;
        };
        if path != wanted {
            continue;
        }
        let size = entry.header().size().map_err(broken)?;
        if size > max {
            return Err(invalid(format!("`{path}` is larger than {max} bytes")));
        }
        let mut buf = Vec::with_capacity(size as usize);
        entry.read_to_end(&mut buf).map_err(broken)?;
        return Ok(Some(buf));
    }
    Ok(None)
}
