//! Password encoding of `home/ierp/bin/prop.xml` (the nccstudio plugin's `Encode` / `AESEncode`).
//!
//! `isEncode=true` homes store datasource passwords as the plugin's custom DES output
//! (`a`-`p` pseudo-hex, key `1231234234L`); values written by older NC versions may start
//! with `#` and are AES/CBC/PKCS5 with the `key.properties` `secret_key` (or the key
//! derived from the local IP when that file is missing).

use aes::Aes128;
use aes::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7};
use std::path::Path;

mod des_tables {
    include!("des_tables.rs");
}

use des_tables::{KP, KS, SPBOX};

const DES_KEY: u64 = 1231_234_234;
const AES_IV: &[u8; 16] = b"1234567890123456";
/// `AESGeneratorKey.KEY_END`.
const AES_KEY_END: [u8; 16] = [43, 65, 23, 6, 0xCA, 0xE8, 0xF0, 0x1A, 7, 34, 0xE3, 0xCC, 0xF2, 0x1B, 0x26, 0x29];

/// The plugin's DES variant: `Encode` wraps it, `AESEncode.decrypt` falls back to it.
#[derive(Clone)]
struct Des {
    subkey1: [u32; 16],
    subkey2: [u32; 16],
}

impl Des {
    fn new(key: u64) -> Self {
        let mut des = Self { subkey1: [0; 16], subkey2: [0; 16] };
        des.set_key(key);
        des
    }

    /// `DES.setKey`: PC-1 style split of the 64-bit key into 28-bit halves, rotated per
    /// [`KS`], then the `KP` tables build two 32-bit subkeys per round.
    fn set_key(&mut self, mut key: u64) {
        let mut t = (key << 36 ^ key) & 0xF0F0_F0F0_0000_0000;
        key ^= t >> 36 | t;
        t = (key << 18 ^ key) & 0xCCCC_0000_CCCC_0000;
        key ^= t | t >> 18;
        t = (key << 9 ^ key) & 0xAA00_AA00_AA00_AA00;
        key ^= t | t >> 9;
        let mut d = (((key >> 28) & 0xFFFF_FF0) | ((key >> 24) & 0xF)) as u32;
        let mut c =
            (((key << 20) & 0xFF0_0000) | ((key << 4) & 0xFF_0000) | ((key >> 12) & 0xFF0) | ((key >> 28) & 0xF))
                as u32;
        for i in 0..16 {
            if KS[i] {
                c = (c << 2 | c >> 26) & 0xFFF_FFFF;
                d = (d << 2 | d >> 26) & 0xFFF_FFFF;
            } else {
                c = (c << 1 | c >> 27) & 0xFFF_FFFF;
                d = (d << 1 | d >> 27) & 0xFFF_FFFF;
            }
            // `d` is rotated like the Java original; the subkeys are built from `c` only.
            let _ = d;
            let t1 = (KP[0][(c >> 22) as usize & 0x3F]
                | KP[1][(((c >> 16) & 0x30) | ((c >> 15) & 0xF)) as usize]
                | KP[2][(((c >> 9) & 0x3C) | ((c >> 8) & 0x3)) as usize]
                | KP[3][(((c >> 3) & 0x20) | ((c >> 1) & 0x18) | (c & 0x7)) as usize]) as u32;
            let t2 = (KP[4][(c >> 22) as usize & 0x3F]
                | KP[5][(((c >> 15) & 0x30) | ((c >> 14) & 0xF)) as usize]
                | KP[6][(c >> 7) as usize & 0x3F]
                | KP[7][(((c >> 1) & 0x3C) | (c & 0x3)) as usize]) as u32;
            self.subkey1[i] =
                (t1 & 0xFF00_0000) | ((t1 & 0xFF00) << 8) | ((t2 & 0xFF00_0000) >> 16) | ((t2 & 0xFF00) >> 8);
            self.subkey2[i] = ((t1 & 0xFF_0000) << 8) | ((t1 & 0xFF) << 16) | ((t2 & 0xFF_0000) >> 8) | (t2 & 0xFF);
        }
    }

    fn ip(d: u64) -> u64 {
        let mut d = d;
        let mut t = (d << 36 ^ d) & 0xF0F0_F0F0_0000_0000;
        d ^= t >> 36 | t;
        t = (d << 48 ^ d) & 0xFFFF_0000_0000_0000;
        d ^= t >> 48 | t;
        t = (d << 30 ^ d) & 0x3333_3333_0000_0000;
        d ^= t >> 30 | t;
        t = (d << 24 ^ d) & 0x00FF_00FF_0000_0000;
        d ^= t >> 24 | t;
        t = (d << 33 ^ d) & 0xAAAA_AAAA_0000_0000;
        d ^ (t >> 33 | t)
    }

    fn rip(d: u64) -> u64 {
        let mut d = d;
        let mut t = (d << 33 ^ d) & 0xAAAA_AAAA_0000_0000;
        d ^= t >> 33 | t;
        t = (d << 24 ^ d) & 0x00FF_00FF_0000_0000;
        d ^= t >> 24 | t;
        t = (d << 30 ^ d) & 0x3333_3333_0000_0000;
        d ^= t >> 30 | t;
        t = (d << 48 ^ d) & 0xFFFF_0000_0000_0000;
        d ^= t >> 48 | t;
        t = (d << 36 ^ d) & 0xF0F0_F0F0_0000_0000;
        d ^ (t >> 36 | t)
    }

    fn round_f(&self, r: u32, round: usize) -> u32 {
        let t1 = r.rotate_right(3) ^ self.subkey1[round];
        let t2 = r.rotate_left(1) ^ self.subkey2[round];
        SPBOX[0][(t1 >> 24) as usize & 0x3F] as u32
            | SPBOX[1][(t2 >> 24) as usize & 0x3F] as u32
            | SPBOX[2][(t1 >> 16) as usize & 0x3F] as u32
            | SPBOX[3][(t2 >> 16) as usize & 0x3F] as u32
            | SPBOX[4][(t1 >> 8) as usize & 0x3F] as u32
            | SPBOX[5][(t2 >> 8) as usize & 0x3F] as u32
            | SPBOX[6][t1 as usize & 0x3F] as u32
            | SPBOX[7][t2 as usize & 0x3F] as u32
    }

    fn encrypt(&self, d: u64) -> u64 {
        let d = Self::ip(d);
        let mut l = (d >> 32) as u32;
        let mut r = d as u32;
        for i in 0..16 {
            let t = l ^ self.round_f(r, i);
            l = r;
            r = t;
        }
        Self::rip(((l as u64) << 32) | r as u64)
    }

    fn decrypt(&self, d: u64) -> u64 {
        let d = Self::ip(d);
        let mut l = (d >> 32) as u32;
        let mut r = d as u32;
        for i in (0..16).rev() {
            let t = l;
            l = r;
            r = t;
            l ^= self.round_f(t, i);
        }
        Self::rip(((l as u64) << 32) | r as u64)
    }
}

fn bytes2long(rd: &[u8; 8]) -> u64 {
    rd.iter().fold(0u64, |acc, &b| (acc << 8) | b as u64)
}

fn long2bytes(sd: u64) -> [u8; 8] {
    let mut out = [0u8; 8];
    let mut sd = sd;
    for slot in out.iter_mut().rev() {
        *slot = sd as u8;
        sd >>= 8;
    }
    out
}

/// The plugin's `Encode`: DES per 8-byte block (space padded), each byte as two `a`-`p`
/// characters (nibble + `a`).
pub fn des_encode(plain: &str) -> String {
    let des = Des::new(DES_KEY);
    let bytes = plain.as_bytes();
    let padded_len = bytes.len() + (8 - bytes.len() % 8) % 8;
    let mut out = String::with_capacity(padded_len * 2);
    for block in 0..padded_len / 8 {
        let mut buf = [0u8; 8];
        for (i, slot) in buf.iter_mut().enumerate() {
            let idx = block * 8 + i;
            *slot = if idx < bytes.len() { bytes[idx] } else { b' ' };
        }
        let enc = long2bytes(des.encrypt(bytes2long(&buf)));
        for byte in enc {
            out.push(((((byte >> 4) & 0xF) as u8) + b'a') as char);
            out.push((((byte & 0xF) as u8) + b'a') as char);
        }
    }
    out
}

/// The plugin's `Encode.decode`: reverses [`des_encode`], trimming the space padding.
pub fn des_decode(encoded: &str) -> String {
    let des = Des::new(DES_KEY);
    let chars: Vec<u8> = encoded.bytes().collect();
    let mut out = String::new();
    for block in 0..chars.len() / 16 {
        let mut buf = [0u8; 8];
        for (i, slot) in buf.iter_mut().enumerate() {
            let hi = chars[block * 16 + i * 2].wrapping_sub(b'a');
            let lo = chars[block * 16 + i * 2 + 1].wrapping_sub(b'a');
            *slot = (hi * 16 + lo) as u8;
        }
        let dec = long2bytes(des.decrypt(bytes2long(&buf)));
        // The Java original builds a String from the platform charset (UTF-8 on Java 18+,
        // GBK on the older JVMs that wrote some homes); ASCII is identical in both.
        let text = match std::str::from_utf8(&dec) {
            Ok(text) => text.to_owned(),
            Err(_) => encoding_rs::GBK.decode(&dec).0.into_owned(),
        };
        out.push_str(&text);
    }
    out.trim().to_owned()
}

/// The AES key of `AESEncode`: `key.properties`' `secret_key`, else the IP-derived key
/// (`AESGeneratorKey.genBindIpKey` returns its seed, not a generated key).
fn aes_key(home: &Path) -> Option<Vec<u8>> {
    let file = home.join("ierp").join("bin").join("key.properties");
    if let Ok(text) = std::fs::read_to_string(&file) {
        for line in text.lines() {
            if let Some((key, value)) = line.split_once('=') {
                if key.trim() == "secret_key" {
                    let hex = value.trim();
                    if hex.len() % 2 == 0 && !hex.is_empty() {
                        let bytes: Option<Vec<u8>> =
                            (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()).collect();
                        if let Some(key) = bytes {
                            return Some(key);
                        }
                    }
                }
            }
        }
    }
    // genTransKey: the local IP in Java's "unicode" charset (UTF-16BE with BOM), then
    // transKey[8..32] ++ KEY_END — `genKey` returns that seed, never the generated key.
    let host = std::net::UdpSocket::bind("0.0.0.0:0")
        .ok()
        .and_then(|s| s.connect("8.8.8.8:80").ok().and_then(|_| s.local_addr().ok()))
        .map(|addr| addr.ip().to_string())
        .filter(|ip| !ip.is_empty() && *ip != "0.0.0.0")
        .unwrap_or_else(|| "uap:localHost".to_owned());
    let mut trans = [0u8; 32];
    let mut unicode = vec![0xFE, 0xFF];
    for unit in host.encode_utf16() {
        unicode.extend_from_slice(&unit.to_be_bytes());
    }
    let take = unicode.len().min(32);
    trans[..take].copy_from_slice(&unicode[..take]);
    let mut key = [0u8; 32];
    key[..24].copy_from_slice(&trans[8..32]);
    key[24..].copy_from_slice(&AES_KEY_END);
    Some(key.to_vec())
}

/// `AESEncode.decrypt`: `#`-prefixed values are AES/CBC/PKCS5, anything else is DES.
/// Returns `None` when an AES value cannot be decoded (no usable key).
pub fn decrypt_password(home: &Path, stored: &str) -> Option<String> {
    if let Some(encoded) = stored.strip_prefix('#') {
        let key = aes_key(home)?;
        let decrypt = match key.len() {
            16 => {
                let mut buf = encoded.as_bytes().to_vec();
                cbc::Decryptor::<Aes128>::new_from_slices(&key, AES_IV)
                    .ok()?
                    .decrypt_padded::<Pkcs7>(&mut buf)
                    .ok()?
                    .to_vec()
            }
            _ => return None,
        };
        let (text, _, _) = encoding_rs::UTF_8.decode(&decrypt);
        return Some(text.into_owned());
    }
    Some(des_decode(stored))
}

/// `PropInfo.setDataSource`: `isEncode` homes store passwords DES-encoded.
pub fn encode_password(is_encode: bool, plain: &str) -> String {
    if is_encode && !plain.is_empty() { des_encode(plain) } else { plain.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vectors produced by the plugin's own `Encode` class loaded from the original
    /// `nccstudio-idea-2026.093001.jar` — the port is only correct if it matches byte for byte.
    #[test]
    fn matches_the_plugin_encoder() {
        assert_eq!(des_encode("123456"), "fhkjjjimdphmoecm");
        assert_eq!(des_decode("fhkjjjimdphmoecm"), "123456");
        assert_eq!(des_encode("password123"), "dpggfoibgikpijbcpdbmembcpmakfali");
        assert_eq!(des_encode("a"), "cjhpfnkkhjcedfio");
        assert_eq!(des_encode(""), "");
        assert_eq!(des_encode("中文密码"), "bploglcbmecednpcabnajiddigejimjh");
        assert_eq!(des_decode("dpggfoibgikpijbcpdbmembcpmakfali"), "password123");
    }

    #[test]
    fn decodes_the_password_of_the_reference_home() {
        // `F:\yonyou_home\8.1\ierp\bin\prop.xml` stores `ghdejajmeiflbclj`.
        assert_eq!(des_decode("ghdejajmeiflbclj"), "123qwe");
    }
}
