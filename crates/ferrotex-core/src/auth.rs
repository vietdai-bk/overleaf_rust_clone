use crate::error::CoreError;
use crate::models::User;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use chrono::{Duration, Utc};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use uuid::Uuid;

const USER_COLORS: &[&str] = &[
    "#1F6E58", "#2563EB", "#B45309", "#9333EA", "#BE123C", "#0F766E", "#4F46E5", "#C2410C",
    "#0369A1", "#4D7C0F",
];

pub fn pick_user_color(seed: &str) -> String {
    let digest = Sha256::digest(seed.as_bytes());
    let idx = (digest[0] as usize) % USER_COLORS.len();
    USER_COLORS[idx].to_string()
}

fn default_tv() -> i64 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthClaims {
    pub sub: String,
    pub email: String,
    pub display_name: String,
    pub color: String,
    #[serde(default)]
    pub is_admin: bool,
    #[serde(default = "default_tv")]
    pub tv: i64,
    #[serde(default)]
    pub guest: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share_token: Option<String>,
    pub exp: usize,
}

#[derive(Clone)]
pub struct AuthService {
    encoding: EncodingKey,
    decoding: DecodingKey,
}

impl AuthService {
    pub fn from_secret(secret: &str) -> Self {
        let bytes = secret.as_bytes();
        Self {
            encoding: EncodingKey::from_secret(bytes),
            decoding: DecodingKey::from_secret(bytes),
        }
    }

    pub async fn load_or_create(data_dir: &Path, env_secret: Option<String>) -> Result<Self, CoreError> {
        if let Some(secret) = env_secret.filter(|s| !s.trim().is_empty()) {
            return Ok(Self::from_secret(secret.trim()));
        }
        tokio::fs::create_dir_all(data_dir).await?;
        let key_path = data_dir.join(".jwt_secret");
        let secret = if key_path.exists() {
            tokio::fs::read_to_string(&key_path).await?.trim().to_string()
        } else {
            let mut buf = [0u8; 32];
            rand::rngs::OsRng.fill_bytes(&mut buf);
            let hex_key = hex::encode(buf);
            tokio::fs::write(&key_path, &hex_key).await?;
            hex_key
        };
        Ok(Self::from_secret(&secret))
    }

    pub fn hash_password(password: &str) -> Result<String, CoreError> {
        if password.len() < 6 {
            return Err(CoreError::BadRequest(
                "password must be at least 6 characters".into(),
            ));
        }
        let salt = SaltString::generate(&mut OsRng);
        let hash = Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map_err(|e| CoreError::Other(format!("password hashing failed: {e}")))?
            .to_string();
        Ok(hash)
    }

    pub fn verify_password(password: &str, hash: &str) -> bool {
        let Ok(parsed) = PasswordHash::new(hash) else {
            return false;
        };
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    }

    pub fn issue_user_token(&self, user: &User) -> Result<String, CoreError> {
        let ttl_days: i64 = std::env::var("FERROTEX_JWT_TTL_DAYS")
            .ok()
            .and_then(|v| v.trim().parse::<i64>().ok())
            .map(|d| d.clamp(1, 90))
            .unwrap_or(30);
        let exp = (Utc::now() + Duration::days(ttl_days)).timestamp() as usize;
        let claims = AuthClaims {
            sub: user.id.clone(),
            email: user.email.clone(),
            display_name: user.display_name.clone(),
            color: user.color.clone(),
            is_admin: user.is_admin,
            tv: user.token_version,
            guest: false,
            share_token: None,
            exp,
        };
        encode(&Header::default(), &claims, &self.encoding)
            .map_err(|e| CoreError::Other(format!("failed to sign token: {e}")))
    }

    pub fn issue_guest_token(
        &self,
        display_name: &str,
        share_token: &str,
    ) -> Result<(String, User), CoreError> {
        let clean_name = display_name.trim();
        let name = if clean_name.is_empty() {
            "Guest"
        } else {
            clean_name
        };
        let id = format!("guest-{}", Uuid::new_v4());
        let color = pick_user_color(&id);
        let user = User {
            id: id.clone(),
            email: format!("{id}@guest.local"),
            display_name: name.to_string(),
            color: color.clone(),
            is_admin: false,
            disabled: false,
            token_version: 1,
            created_at: Utc::now(),
        };
        let exp = (Utc::now() + Duration::days(7)).timestamp() as usize;
        let claims = AuthClaims {
            sub: user.id.clone(),
            email: user.email.clone(),
            display_name: user.display_name.clone(),
            color,
            is_admin: false,
            tv: 1,
            guest: true,
            share_token: Some(share_token.to_string()),
            exp,
        };
        let token = encode(&Header::default(), &claims, &self.encoding)
            .map_err(|e| CoreError::Other(format!("failed to sign guest token: {e}")))?;
        Ok((token, user))
    }

    pub fn verify_token(&self, token: &str) -> Result<AuthClaims, CoreError> {
        let data = decode::<AuthClaims>(token, &self.decoding, &Validation::default())
            .map_err(|e| CoreError::Unauthorized(format!("invalid token: {e}")))?;
        Ok(data.claims)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_hash_and_verify() {
        let hash = AuthService::hash_password("hunter2").unwrap();
        assert!(AuthService::verify_password("hunter2", &hash));
        assert!(!AuthService::verify_password("wrongpass", &hash));
    }

    #[test]
    fn jwt_user_and_guest_roundtrip() {
        let auth = AuthService::from_secret("super-secret-test-key-123456");
        let user = User {
            id: "u1".into(),
            email: "alice@example.com".into(),
            display_name: "Alice".into(),
            color: pick_user_color("alice@example.com"),
            is_admin: true,
            disabled: false,
            token_version: 3,
            created_at: Utc::now(),
        };
        let token = auth.issue_user_token(&user).unwrap();
        let claims = auth.verify_token(&token).unwrap();
        assert_eq!(claims.sub, "u1");
        assert_eq!(claims.email, "alice@example.com");
        assert!(claims.is_admin);
        assert_eq!(claims.tv, 3);
        assert!(!claims.guest);

        let (guest_token, guest_user) = auth.issue_guest_token("Bob", "tok123").unwrap();
        let gclaims = auth.verify_token(&guest_token).unwrap();
        assert!(gclaims.guest);
        assert_eq!(gclaims.display_name, "Bob");
        assert_eq!(gclaims.share_token.as_deref(), Some("tok123"));
        assert_eq!(gclaims.sub, guest_user.id);
    }
}
