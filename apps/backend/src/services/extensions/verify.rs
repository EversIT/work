//! The host call `verify`: lets a module check the signature a sender put on a call from outside (a
//! webhook) without ever holding the secret. The module names a secret setting and hands over the message
//! that was signed and the signature it was sent; work computes HMAC-SHA256 with the secret, compares in
//! constant time and returns only whether they match, never the MAC itself.

use base64::{engine::general_purpose::STANDARD, Engine};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::Value;
use sha2::Sha256;

/// What the module asks: `{"secret": "<key of a secret setting>", "message": "…", "signature": "…",
/// "messageEncoding"?: "utf8"|"base64", "signatureEncoding"?: "hex"|"base64"}`.
pub struct Check {
    pub secret: String,
    pub message: Vec<u8>,
    pub signature: Vec<u8>,
}

fn text<'a>(q: &'a Value, key: &str) -> Result<&'a str, &'static str> {
    q.get(key)
        .and_then(Value::as_str)
        .ok_or("secret, message and signature are needed")
}

pub fn parse(q: &Value) -> Result<Check, &'static str> {
    let message = match q.get("messageEncoding").and_then(Value::as_str) {
        None | Some("utf8") => text(q, "message")?.as_bytes().to_vec(),
        Some("base64") => STANDARD
            .decode(text(q, "message")?)
            .map_err(|_| "the message is not base64")?,
        Some(_) => return Err("messageEncoding is utf8 or base64"),
    };
    let signature = text(q, "signature")?;
    let signature = match q.get("signatureEncoding").and_then(Value::as_str) {
        None | Some("hex") => hex_decode(signature).ok_or("the signature is not hex")?,
        Some("base64") => STANDARD
            .decode(signature)
            .map_err(|_| "the signature is not base64")?,
        Some(_) => return Err("signatureEncoding is hex or base64"),
    };
    Ok(Check {
        secret: text(q, "secret")?.to_owned(),
        message,
        signature,
    })
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

/// Whether `signature` is the HMAC-SHA256 of `message` under `secret`. The comparison takes the same time
/// wherever the two differ; a signature of the wrong length is simply not valid.
pub fn matches(secret: &str, message: &[u8], signature: &[u8]) -> bool {
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(message);
    mac.verify_slice(signature).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // RFC 4231, test case 2.
    const KEY: &str = "Jefe";
    const MESSAGE: &str = "what do ya want for nothing?";
    const MAC: &str = "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843";

    #[test]
    fn it_agrees_with_the_published_test_vector_and_nothing_else() {
        let mac = hex_decode(MAC).unwrap();
        assert!(matches(KEY, MESSAGE.as_bytes(), &mac));
        assert!(!matches("jefe", MESSAGE.as_bytes(), &mac));
        assert!(!matches(KEY, b"what do ya want for nothing", &mac));
        let mut bad = mac.clone();
        bad[31] ^= 1;
        assert!(!matches(KEY, MESSAGE.as_bytes(), &bad));
        // Too short or too long is not valid, and not an error either.
        assert!(!matches(KEY, MESSAGE.as_bytes(), &mac[..16]));
        assert!(!matches(KEY, MESSAGE.as_bytes(), &[]));
    }

    #[test]
    fn the_question_is_read_strictly() {
        let ok = |v: Value| parse(&v).map(|c| (c.message, c.signature));
        let q = json!({"secret": "k", "message": "hi", "signature": "00ff"});
        assert_eq!(ok(q).unwrap(), (b"hi".to_vec(), vec![0, 255]));
        // Upper case hex and base64 both come from the wild.
        assert!(ok(json!({"secret": "k", "message": "hi", "signature": "00FF"})).is_ok());
        let b = ok(
            json!({"secret": "k", "message": "aGk=", "messageEncoding": "base64",
                          "signature": "AP8=", "signatureEncoding": "base64"}),
        )
        .unwrap();
        assert_eq!(b, (b"hi".to_vec(), vec![0, 255]));
        for bad in [
            json!({"message": "hi", "signature": "00"}),
            json!({"secret": "k", "signature": "00"}),
            json!({"secret": "k", "message": "hi"}),
            json!({"secret": 1, "message": "hi", "signature": "00"}),
            json!({"secret": "k", "message": "hi", "signature": "0"}),
            json!({"secret": "k", "message": "hi", "signature": "zz"}),
            json!({"secret": "k", "message": "hi", "signature": "é"}),
            json!({"secret": "k", "message": "!!", "messageEncoding": "base64", "signature": "00"}),
            json!({"secret": "k", "message": "hi", "messageEncoding": "latin1", "signature": "00"}),
            json!({"secret": "k", "message": "hi", "signature": "00", "signatureEncoding": "x"}),
        ] {
            assert!(parse(&bad).is_err(), "{bad}");
        }
    }
}
