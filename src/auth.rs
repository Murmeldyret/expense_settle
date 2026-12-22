use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, KeyInit},
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use rand;
use time::Duration;
use uuid::Uuid;

pub const AUTH_COOKIE_MAX_AGE: Duration = Duration::seconds(90 * 24 * 60 * 60);

pub fn build_auth_cookie(value: String) -> actix_web::cookie::Cookie<'static> {
    actix_web::cookie::Cookie::build("auth_token", value)
        .path("/")
        .http_only(true)
        .max_age(AUTH_COOKIE_MAX_AGE)
        .finish()
}

#[derive(Debug)]
pub enum AuthError {
    EncryptionError,
    DecryptionError,
    InvalidFormat,
}

pub struct AuthManager {
    key: [u8; 32],
}

impl AuthManager {
    pub fn new(key: [u8; 32]) -> Self {
        Self { key }
    }

    /// Encrypts a UUID and returns a base64 encoded string.
    /// The format is: base64(nonce + ciphertext)
    pub fn encrypt_uuid(&self, uuid: Uuid) -> Result<String, AuthError> {
        let cipher =
            Aes256Gcm::new_from_slice(&self.key).map_err(|_| AuthError::EncryptionError)?;

        let mut nonce_bytes = [0u8; 12];
        let mut thread_rng = rand::rng();
        thread_rng.reseed().unwrap();
        rand::fill(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);

        let uuid_bytes = uuid.as_bytes();
        let ciphertext = cipher
            .encrypt(nonce, &uuid_bytes[..])
            .map_err(|_| AuthError::EncryptionError)?;

        // Combine nonce and ciphertext
        let mut combined = nonce_bytes.to_vec();
        combined.extend_from_slice(&ciphertext);

        Ok(BASE64.encode(combined))
    }

    /// Decrypts a base64 encoded string to recover the UUID.
    pub fn decrypt_uuid(&self, encrypted_str: &str) -> Result<Uuid, AuthError> {
        let combined = BASE64
            .decode(encrypted_str)
            .map_err(|_| AuthError::InvalidFormat)?;

        if combined.len() < 12 {
            return Err(AuthError::InvalidFormat);
        }

        let (nonce_bytes, ciphertext) = combined.split_at(12);
        let nonce = Nonce::from_slice(nonce_bytes);

        let cipher =
            Aes256Gcm::new_from_slice(&self.key).map_err(|_| AuthError::EncryptionError)?;

        let decrypted_bytes = cipher
            .decrypt(nonce, ciphertext)
            .map_err(|_| AuthError::DecryptionError)?;

        let uuid = Uuid::from_slice(&decrypted_bytes).map_err(|_| AuthError::InvalidFormat)?;

        Ok(uuid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encrypt_decrypt() {
        let key = [0u8; 32];
        let auth = AuthManager::new(key);
        let uuid = Uuid::nil();

        let encrypted = auth.encrypt_uuid(uuid).expect("Encryption failed");
        let decrypted = auth.decrypt_uuid(&encrypted).expect("Decryption failed");

        assert_eq!(uuid, decrypted);
    }

    #[test]
    fn test_invalid_decryption() {
        let key = [0u8; 32];
        let auth = AuthManager::new(key);
        let uuid = Uuid::nil();

        let mut encrypted = auth.encrypt_uuid(uuid).expect("Encryption failed");
        // Tamper with the string
        encrypted.replace_range(0..1, "X");

        let result = auth.decrypt_uuid(&encrypted);
        assert!(result.is_err());
    }
}
