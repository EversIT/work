//! The pictures of an app (an icon, screenshots) that an administrator looks at before deciding to
//! install it. They come from a repository or from a package: neither is trusted to say what a file is.
//! A file is served only if its first bytes say it is a PNG, a JPEG or a WebP image (never SVG, which
//! can carry script), under a type work picked, so a file that is something else is not served at all.

use std::sync::Mutex;

use bytes::Bytes;

/// What an image really is, by its first bytes.
pub fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

const CACHE_ITEMS: usize = 32;
static CACHE: Mutex<Vec<(String, Bytes)>> = Mutex::new(Vec::new());

/// A picture fetched lately, by the hash that names it.
pub fn cached(key: &str) -> Option<Bytes> {
    let c = CACHE.lock().ok()?;
    c.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

pub fn remember(key: &str, bytes: Bytes) {
    if let Ok(mut c) = CACHE.lock() {
        c.retain(|(k, _)| k != key);
        c.push((key.to_owned(), bytes));
        while c.len() > CACHE_ITEMS {
            c.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_raster_images_are_pictures() {
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0, 0]), Some("image/jpeg"));
        assert_eq!(sniff(b"RIFF\x10\0\0\0WEBPVP8 "), Some("image/webp"));
        // What carries script, or only says it is a picture in its name, is not one.
        assert_eq!(
            sniff(b"<svg xmlns='http://www.w3.org/2000/svg'><script/></svg>"),
            None
        );
        assert_eq!(sniff(b"<html><script>alert(1)</script>"), None);
        assert_eq!(sniff(b"GIF89a"), None);
        assert_eq!(sniff(b""), None);
        assert_eq!(sniff(b"RIFF\x10\0\0\0WAVEfmt "), None);
    }
}
