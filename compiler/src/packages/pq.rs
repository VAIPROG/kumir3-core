//! The signed input is independent of Git's object format and checkout settings.
use aws_lc_rs::signature::{ML_DSA_65, UnparsedPublicKey};
use sha2::{Digest, Sha256, Sha512};
use std::collections::BTreeMap;

pub(super) type Files = BTreeMap<String, Vec<u8>>;
pub(super) const PUBLIC: &str = "kumir.mldsa65.pub";
pub(super) const SIGNATURE: &str = "kumir.mldsa65.sig";

pub(super) fn source(name: &str) -> bool {
    name.ends_with(".kum") || name.rsplit('/').next() == Some("kumir.toml")
}

pub(super) fn message(files: &Files) -> Result<Vec<u8>, String> {
    use std::io::Write;
    for required in ["kumir.toml", "kumir.pub", PUBLIC] {
        if !files.contains_key(required) {
            return Err(format!("ML-DSA-65: отсутствует {required}"));
        }
    }
    let mut data = b"KuMir-package-ML-DSA-65-v1\n".to_vec();
    for (path, bytes) in files {
        if path != SIGNATURE {
            writeln!(data, "{:x} {}:{path}", Sha512::digest(bytes), path.len())
                .expect("writing to Vec");
        }
    }
    Ok(data)
}

pub(super) fn verify(files: &Files, pin: &str) -> Result<(), String> {
    let input = message(files)?;
    let public = &files[PUBLIC];
    if format!("{:x}", Sha256::digest(public)) != pin {
        return Err("ML-DSA-65: неверный отпечаток ключа".into());
    }
    let signature = files
        .get(SIGNATURE)
        .ok_or("ML-DSA-65: отсутствует подпись")?;
    UnparsedPublicKey::new(&ML_DSA_65, public)
        .verify(&input, signature)
        .map_err(|_| "ML-DSA-65: неверная подпись".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::signature::{KeyPair, ML_DSA_65_SIGNING, PqdsaKeyPair};

    #[test]
    fn dual_signature_binds_paths_contents_and_both_keys() {
        let signer = PqdsaKeyPair::generate(&ML_DSA_65_SIGNING).unwrap();
        let public = signer.public_key().as_ref().to_vec();
        let pin = format!("{:x}", Sha256::digest(&public));
        let mut files = Files::from([
            (PUBLIC.into(), public),
            ("kumir.pub".into(), b"ssh key".to_vec()),
            ("kumir.toml".into(), b"[package]".to_vec()),
            ("src/часть.kum".into(), b"source".to_vec()),
        ]);
        assert!(verify(&files, &pin).is_err());
        let mut sig = vec![0; ML_DSA_65_SIGNING.signature_len()];
        let len = signer.sign(&message(&files).unwrap(), &mut sig).unwrap();
        sig.truncate(len);
        files.insert(SIGNATURE.into(), sig);
        verify(&files, &pin).unwrap();
        assert!(verify(&files, &"0".repeat(64)).is_err());
        for name in files.keys() {
            let mut changed = files.clone();
            changed.get_mut(name).unwrap()[0] ^= 1;
            assert!(verify(&changed, &pin).is_err(), "{name}");
        }
        let bytes = files.remove("src/часть.kum").unwrap();
        files.insert("src/другая.kum".into(), bytes);
        assert!(verify(&files, &pin).is_err());
    }
}
