//! The backup file format.
//!
//! ```text
//! "WORKBAK1"  flags(u8: 1 = encrypted)  [key id: 8 bytes, when encrypted]
//! body: gzip of records, encrypted in frames when a key is set
//! ```
//!
//! Records: `M` manifest (u32 length, JSON), `F` stored file (u16 name length, name, u64 size,
//! bytes), `T` table (u16 name length, name) followed by `D` chunks (u32 length, `COPY` text data)
//! and an `E`, and `Z` at the very end. An archive without its `Z` was cut off and is refused.
//!
//! Encryption is AES-256-GCM over frames of at most 1 MiB: `u32 length | nonce (12) | ciphertext`,
//! the frame's number and whether it is the last bound in as associated data, so frames can be
//! neither reordered, nor dropped, nor the archive cut short without notice. The key id (the start
//! of the key's SHA-256) tells a wrong key from a damaged file.

use std::io::{self, Read, Write};

use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use sha2::{Digest, Sha256};

const MAGIC: &[u8; 8] = b"WORKBAK1";
const FRAME: usize = 1024 * 1024;
const LAST: u32 = 0x8000_0000;

fn key_id(key: &[u8; 32]) -> [u8; 8] {
    let d = Sha256::digest(key);
    d[..8].try_into().expect("8 bytes")
}

fn aad(index: u64, last: bool) -> [u8; 9] {
    let mut a = [0u8; 9];
    a[..8].copy_from_slice(&index.to_be_bytes());
    a[8] = u8::from(last);
    a
}

fn invalid(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

/// Encrypts what is written to it in frames (or passes it through without a key).
pub struct Sealer<W: Write> {
    inner: W,
    cipher: Option<Aes256Gcm>,
    buf: Vec<u8>,
    index: u64,
}

impl<W: Write> Sealer<W> {
    pub fn new(mut inner: W, key: Option<&[u8; 32]>) -> io::Result<Self> {
        inner.write_all(MAGIC)?;
        match key {
            Some(k) => {
                inner.write_all(&[1])?;
                inner.write_all(&key_id(k))?;
            }
            None => inner.write_all(&[0])?,
        }
        Ok(Self {
            inner,
            cipher: key.map(|k| Aes256Gcm::new(k.into())),
            buf: Vec::with_capacity(FRAME),
            index: 0,
        })
    }

    fn seal(&mut self, last: bool) -> io::Result<()> {
        let Some(cipher) = &self.cipher else {
            return Ok(());
        };
        let mut nonce = [0u8; 12];
        crate::security::auth::os_random(&mut nonce);
        let ct = cipher
            .encrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: &self.buf,
                    aad: &aad(self.index, last),
                },
            )
            .map_err(|_| invalid("encryption failed"))?;
        let len = u32::try_from(ct.len()).map_err(|_| invalid("frame too large"))?;
        self.inner
            .write_all(&(len | if last { LAST } else { 0 }).to_be_bytes())?;
        self.inner.write_all(&nonce)?;
        self.inner.write_all(&ct)?;
        self.buf.clear();
        self.index += 1;
        Ok(())
    }

    /// Writes the last frame; the archive is complete only after this.
    pub fn finish(mut self) -> io::Result<W> {
        self.seal(true)?;
        self.inner.flush()?;
        Ok(self.inner)
    }
}

impl<W: Write> Write for Sealer<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.cipher.is_none() {
            return self.inner.write(data);
        }
        let n = data.len().min(FRAME - self.buf.len());
        self.buf.extend_from_slice(&data[..n]);
        if self.buf.len() == FRAME {
            self.seal(false)?;
        }
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Reads what a `Sealer` wrote, checking every frame.
pub struct Opener<R: Read> {
    inner: R,
    cipher: Option<Aes256Gcm>,
    buf: Vec<u8>,
    pos: usize,
    index: u64,
    done: bool,
}

impl<R: Read> Opener<R> {
    pub fn new(mut inner: R, key: Option<&[u8; 32]>) -> io::Result<Self> {
        let mut magic = [0u8; 8];
        inner.read_exact(&mut magic)?;
        if &magic != MAGIC {
            return Err(invalid("this is not a backup of work"));
        }
        let mut flags = [0u8; 1];
        inner.read_exact(&mut flags)?;
        let cipher = match (flags[0], key) {
            (0, _) => None,
            (1, Some(k)) => {
                let mut id = [0u8; 8];
                inner.read_exact(&mut id)?;
                if id != key_id(k) {
                    return Err(invalid(
                        "the backup was encrypted with another WORK_BACKUP_KEY",
                    ));
                }
                Some(Aes256Gcm::new(k.into()))
            }
            (1, None) => {
                return Err(invalid(
                    "the backup is encrypted; set WORK_BACKUP_KEY to the key it was made with",
                ))
            }
            _ => return Err(invalid("unknown backup format")),
        };
        Ok(Self {
            inner,
            cipher,
            buf: vec![],
            pos: 0,
            index: 0,
            done: false,
        })
    }

    fn next_frame(&mut self) -> io::Result<()> {
        let Some(cipher) = &self.cipher else {
            return Ok(());
        };
        let mut head = [0u8; 4];
        self.inner
            .read_exact(&mut head)
            .map_err(|_| invalid("the backup is cut off"))?;
        let raw = u32::from_be_bytes(head);
        let last = raw & LAST != 0;
        let len = (raw & !LAST) as usize;
        if len > FRAME + 16 {
            return Err(invalid("damaged backup"));
        }
        let mut nonce = [0u8; 12];
        self.inner.read_exact(&mut nonce)?;
        let mut ct = vec![0u8; len];
        self.inner
            .read_exact(&mut ct)
            .map_err(|_| invalid("the backup is cut off"))?;
        self.buf = cipher
            .decrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: &ct,
                    aad: &aad(self.index, last),
                },
            )
            .map_err(|_| invalid("the backup is damaged or was changed"))?;
        self.pos = 0;
        self.index += 1;
        self.done = last;
        Ok(())
    }
}

impl<R: Read> Read for Opener<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.cipher.is_none() {
            return self.inner.read(out);
        }
        while self.pos == self.buf.len() {
            if self.done {
                return Ok(0);
            }
            self.next_frame()?;
        }
        let n = out.len().min(self.buf.len() - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

// ---- records ------------------------------------------------------------------------------------

pub fn write_manifest(w: &mut impl Write, json: &[u8]) -> io::Result<()> {
    w.write_all(b"M")?;
    w.write_all(&(json.len() as u32).to_be_bytes())?;
    w.write_all(json)
}

pub fn write_file(w: &mut impl Write, name: &str, data: &[u8]) -> io::Result<()> {
    w.write_all(b"F")?;
    w.write_all(&(name.len() as u16).to_be_bytes())?;
    w.write_all(name.as_bytes())?;
    w.write_all(&(data.len() as u64).to_be_bytes())?;
    w.write_all(data)
}

pub fn begin_table(w: &mut impl Write, name: &str) -> io::Result<()> {
    w.write_all(b"T")?;
    w.write_all(&(name.len() as u16).to_be_bytes())?;
    w.write_all(name.as_bytes())
}

pub fn table_data(w: &mut impl Write, chunk: &[u8]) -> io::Result<()> {
    w.write_all(b"D")?;
    w.write_all(&(chunk.len() as u32).to_be_bytes())?;
    w.write_all(chunk)
}

pub fn end_table(w: &mut impl Write) -> io::Result<()> {
    w.write_all(b"E")
}

pub fn end(w: &mut impl Write) -> io::Result<()> {
    w.write_all(b"Z")
}

#[derive(Debug, PartialEq)]
pub enum Record {
    Manifest(Vec<u8>),
    File { name: String, data: Vec<u8> },
    Table(String),
    Data(Vec<u8>),
    EndTable,
    End,
}

/// Largest single piece read into memory: a stored file or a manifest.
const MAX_PIECE: u64 = 2 * 1024 * 1024 * 1024;

pub fn read_record(r: &mut impl Read) -> io::Result<Record> {
    let mut tag = [0u8; 1];
    r.read_exact(&mut tag)
        .map_err(|_| invalid("the backup is cut off"))?;
    let mut u16b = [0u8; 2];
    let mut u32b = [0u8; 4];
    let mut u64b = [0u8; 8];
    let bytes = |r: &mut dyn Read, n: u64| -> io::Result<Vec<u8>> {
        if n > MAX_PIECE {
            return Err(invalid("damaged backup"));
        }
        let mut v = vec![0u8; n as usize];
        r.read_exact(&mut v)
            .map_err(|_| invalid("the backup is cut off"))?;
        Ok(v)
    };
    let mut name = |r: &mut dyn Read| -> io::Result<String> {
        r.read_exact(&mut u16b)?;
        let n = u16::from_be_bytes(u16b) as usize;
        let mut v = vec![0u8; n];
        r.read_exact(&mut v)?;
        String::from_utf8(v).map_err(|_| invalid("damaged backup"))
    };
    Ok(match tag[0] {
        b'M' => {
            r.read_exact(&mut u32b)?;
            Record::Manifest(bytes(r, u64::from(u32::from_be_bytes(u32b)))?)
        }
        b'F' => {
            let n = name(r)?;
            r.read_exact(&mut u64b)?;
            let data = bytes(r, u64::from_be_bytes(u64b))?;
            Record::File { name: n, data }
        }
        b'T' => Record::Table(name(r)?),
        b'D' => {
            r.read_exact(&mut u32b)?;
            Record::Data(bytes(r, u64::from(u32::from_be_bytes(u32b)))?)
        }
        b'E' => Record::EndTable,
        b'Z' => Record::End,
        _ => return Err(invalid("damaged backup")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{read::GzDecoder, write::GzEncoder, Compression};

    fn build(key: Option<&[u8; 32]>, big: usize) -> Vec<u8> {
        let sealer = Sealer::new(Vec::new(), key).unwrap();
        let mut gz = GzEncoder::new(sealer, Compression::fast());
        write_manifest(&mut gz, br#"{"format":1}"#).unwrap();
        write_file(&mut gz, "f1", b"file bytes").unwrap();
        begin_table(&mut gz, "users").unwrap();
        // Incompressible data larger than a frame, to cross frame boundaries.
        let mut noise = vec![0u8; big];
        crate::security::auth::os_random(&mut noise);
        table_data(&mut gz, &noise).unwrap();
        end_table(&mut gz).unwrap();
        end(&mut gz).unwrap();
        gz.finish().unwrap().finish().unwrap()
    }

    fn read_all(bytes: &[u8], key: Option<&[u8; 32]>) -> io::Result<Vec<Record>> {
        let mut r = GzDecoder::new(Opener::new(bytes, key)?);
        let mut out = vec![];
        loop {
            let rec = read_record(&mut r)?;
            let end = rec == Record::End;
            out.push(rec);
            if end {
                return Ok(out);
            }
        }
    }

    #[test]
    fn round_trip_plain_and_encrypted() {
        let key = [9u8; 32];
        for k in [None, Some(&key)] {
            let bytes = build(k, 3 * FRAME + 17);
            assert_eq!(bytes[8] == 1, k.is_some());
            let recs = read_all(&bytes, k).unwrap();
            assert_eq!(recs[0], Record::Manifest(br#"{"format":1}"#.to_vec()));
            assert_eq!(
                recs[1],
                Record::File {
                    name: "f1".into(),
                    data: b"file bytes".to_vec()
                }
            );
            assert_eq!(recs[2], Record::Table("users".into()));
            assert!(matches!(&recs[3], Record::Data(d) if d.len() == 3 * FRAME + 17));
            assert_eq!(recs.last(), Some(&Record::End));
        }
    }

    #[test]
    fn wrong_key_tampering_and_truncation_are_caught() {
        let key = [9u8; 32];
        let bytes = build(Some(&key), 10);
        let err = read_all(&bytes, Some(&[1u8; 32])).unwrap_err();
        assert!(err.to_string().contains("another"), "{err}");
        assert!(read_all(&bytes, None)
            .unwrap_err()
            .to_string()
            .contains("WORK_BACKUP_KEY"));
        let mut changed = bytes.clone();
        let n = changed.len();
        changed[n - 5] ^= 1;
        assert!(read_all(&changed, Some(&key)).is_err());
        // Cut after the first frame header: refused, not read as a short archive.
        let cut = &bytes[..bytes.len() - 3];
        assert!(read_all(cut, Some(&key)).is_err());
        assert!(read_all(b"not a backup at all", None).is_err());
    }
}
