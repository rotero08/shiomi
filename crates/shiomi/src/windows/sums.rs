//! Is a file really ours, and is it whole? Windows brings what is needed to find out.
use anyhow::{Context, Result, ensure};
use windows::Win32::Security::Cryptography::{
    BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALG_HANDLE, BCRYPT_ECDSA_PUBLIC_P256_MAGIC, BCRYPT_FLAGS,
    BCRYPT_HASH_HANDLE, BCRYPT_KEY_HANDLE, BCRYPT_SHA256_ALG_HANDLE, BCryptCreateHash, BCryptDestroyHash,
    BCryptDestroyKey, BCryptFinishHash, BCryptHashData, BCryptImportKeyPair, BCryptVerifySignature,
};

/// The open half of the key for new versions. The other half never leaves the computer where they are made.
const KEY: &str = "2ff55f0bc91232a52df52041df7a7a602a2c53f8e5cdf1e9143325d1b680b27773a840f3447222250ef59b7231f5366f8ee39878dd71505a2a0008d8fc82cc88";

/// A sum (SHA-256) that grows with every piece of a file.
pub struct Sum(BCRYPT_HASH_HANDLE);

impl Sum {
    pub fn new() -> Result<Self> {
        let mut sum = Self(BCRYPT_HASH_HANDLE::default());
        unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut sum.0, None, None, 0) }.ok().context("begin a sum")?;
        Ok(sum)
    }
    pub fn add(&mut self, piece: &[u8]) -> Result<()> {
        unsafe { BCryptHashData(self.0, piece, 0) }.ok().context("add to a sum")
    }
    pub fn done(self) -> Result<[u8; 32]> {
        let mut sum = [0; 32];
        unsafe { BCryptFinishHash(self.0, &mut sum, 0) }.ok().context("end a sum")?;
        Ok(sum)
    }
}

impl Drop for Sum {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            _ = unsafe { BCryptDestroyHash(self.0) };
        }
    }
}

pub fn of(text: &[u8]) -> Result<[u8; 32]> {
    let mut sum = Sum::new()?;
    sum.add(text)?;
    sum.done()
}

/// Was this text signed with our key?
pub fn is_ours(text: &[u8], signature: &[u8]) -> Result<()> {
    ensure!(signature.len() == 64, "the signature has a wrong length");
    let mut about = Vec::from(BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
    about.extend(32u32.to_le_bytes());
    about.extend(from_hex(KEY).context("our own key")?);
    let mut key = BCRYPT_KEY_HANDLE::default();
    unsafe { BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, BCRYPT_ECCPUBLIC_BLOB, &mut key, &about, 0) }
        .ok()
        .context("our own key")?;
    let said = of(text)
        .and_then(|sum| Ok(unsafe { BCryptVerifySignature(key, None, &sum, signature, BCRYPT_FLAGS(0)) }.ok()?));
    _ = unsafe { BCryptDestroyKey(key) };
    said.context("the signature does not fit")
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || text.len() % 2 != 0 {
        return None;
    }
    (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_are_the_usual_ones() {
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(to_hex(&of(b"abc").unwrap()), abc);
        assert_eq!(from_hex(abc).unwrap(), of(b"abc").unwrap());
        assert_eq!((from_hex("abc"), from_hex("zz"), from_hex("é")), (None, None, None));
    }

    #[test]
    fn only_our_signature_counts() {
        let signature = from_hex(SIGNED).unwrap();
        is_ours(b"a test of Shiomi", &signature).unwrap();
        assert!(is_ours(b"a test of shiomi", &signature).is_err());
        let mut other = signature.clone();
        other[10] ^= 1;
        assert!(is_ours(b"a test of Shiomi", &other).is_err());
        assert!(is_ours(b"a test of Shiomi", &signature[1..]).is_err());
    }

    /// Made once with our key.
    const SIGNED: &str = "5777e5d0b3464241812f1d9ac2039ca703432a69528cf6b0837f07ebd9a848bb555fe8c744fc924a35891f3a0e22f287ceeaaaa0b01ecd235ee088684863bb42";
}
