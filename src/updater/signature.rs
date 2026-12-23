// Updates are signed with minisign: the checksum only says a download arrived whole, and whoever could replace a
// release's files could replace it too. The release workflow signs with a key only its signing step can read; this
// is the other half, built into the app. How to make the pair is in README.md ("How to release").
use minisign_verify::{PublicKey, Signature};

// Blank until the owner has made a key. From the first version that carries one, an update without a good signature
// is refused, so the key must not be lost: apps already installed accept no other.
pub(super) const PUBLIC_KEY: &str = include_str!("../../packaging/update-key.pub");

pub(super) fn required(key: &str) -> bool {
    !key.trim().is_empty()
}

// What the signed comment says a file is. Without it an old release, rightly signed, could be passed off as new.
fn comment(version: &str, asset: &str) -> String {
    format!("waffle {version} {asset}")
}

pub(super) fn check(key: &str, file: &[u8], signature: &str, version: &str, asset: &str) -> Result<(), String> {
    let key = PublicKey::decode(key.trim()).map_err(|e| format!("this build's update key: {e}"))?;
    let signature = Signature::decode(signature).map_err(|e| format!("update signature: {e}"))?;
    key.verify(file, &signature, false).map_err(|e| format!("update signature: {e}"))?;
    let expected = comment(version, asset);
    match signature.trusted_comment() {
        signed if signed == expected => Ok(()),
        signed => Err(format!("update signed as \"{signed}\", not \"{expected}\"")),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    const ASSET: &str = "waffle-macos-aarch64.zip";

    // A new key's public half, and `file` signed with it as `comment`.
    pub(in super::super) fn signed(file: &[u8], comment: &str) -> (String, String) {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let signature = minisign::sign(Some(&pair.pk), &pair.sk, file, Some(comment), None).unwrap();
        (pair.pk.to_box().unwrap().to_string(), signature.into_string())
    }

    #[test]
    fn accepts_only_this_file_from_this_key_for_this_version() {
        let (key, signature) = signed(b"the build", "waffle 0.44.0 waffle-macos-aarch64.zip");
        let check = |key: &str, file: &[u8], version, asset| check(key, file, &signature, version, asset);
        assert_eq!(check(&key, b"the build", "0.44.0", ASSET), Ok(()));
        assert!(check(&key, b"another build", "0.44.0", ASSET).is_err());
        assert!(check(&key, b"the build", "0.45.0", ASSET).unwrap_err().contains("signed as"), "an old build passed off as new");
        assert!(check(&key, b"the build", "0.44.0", "waffle-macos-x86_64.zip").is_err());
        assert!(check(&signed(b"", "").0, b"the build", "0.44.0", ASSET).is_err(), "someone else's key");
        assert!(super::check(&key, b"the build", "", "0.44.0", ASSET).is_err());
    }

    #[test]
    fn the_key_in_the_app_is_blank_or_readable() {
        assert!(!required(PUBLIC_KEY) || PublicKey::decode(PUBLIC_KEY.trim()).is_ok());
    }
}
