use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    XChaCha20Poly1305, XNonce,
};

fn cipher() -> Result<XChaCha20Poly1305, &'static str> {
    let key = std::env::var("FORGE_SECRET_KEY").map_err(|_| "FORGE_SECRET_KEY is required")?;
    let key = hex::decode(key).map_err(|_| "FORGE_SECRET_KEY must be 64 hexadecimal characters")?;
    XChaCha20Poly1305::new_from_slice(&key)
        .map_err(|_| "FORGE_SECRET_KEY must be 64 hexadecimal characters")
}

fn associated_data(org: &str, project: &str, name: &str) -> String {
    format!(
        "{}:{}{}:{}{}:{}",
        org.len(),
        org,
        project.len(),
        project,
        name.len(),
        name
    )
}

pub fn encrypt(org: &str, project: &str, name: &str, value: &str) -> Result<String, &'static str> {
    let mut nonce = [0u8; 24];
    getrandom::getrandom(&mut nonce).map_err(|_| "random number generation failed")?;
    let aad = associated_data(org, project, name);
    let ciphertext = cipher()?
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: value.as_bytes(),
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| "secret encryption failed")?;
    let mut output = nonce.to_vec();
    output.extend(ciphertext);
    Ok(hex::encode(output))
}

pub fn decrypt(
    org: &str,
    project: &str,
    name: &str,
    encoded: &str,
) -> Result<String, &'static str> {
    let bytes = hex::decode(encoded).map_err(|_| "invalid stored secret")?;
    if bytes.len() < 40 {
        return Err("invalid stored secret");
    }
    let aad = associated_data(org, project, name);
    let plaintext = cipher()?
        .decrypt(
            XNonce::from_slice(&bytes[..24]),
            Payload {
                msg: &bytes[24..],
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| "secret decryption failed")?;
    String::from_utf8(plaintext).map_err(|_| "invalid stored secret")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encryption_is_random_and_bound_to_secret_identity() {
        std::env::set_var(
            "FORGE_SECRET_KEY",
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        );
        let first = encrypt("org", "project", "TOKEN", "test-value").unwrap();
        let second = encrypt("org", "project", "TOKEN", "test-value").unwrap();
        assert_ne!(first, second);
        assert_eq!(
            decrypt("org", "project", "TOKEN", &first).unwrap(),
            "test-value"
        );
        assert!(decrypt("org", "other", "TOKEN", &first).is_err());
        assert!(decrypt("org", "project", "OTHER", &first).is_err());
    }
}
