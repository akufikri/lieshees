use std::sync::{Arc, LazyLock};

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Serialize;
use serde_json::json;
use tokio::sync::Semaphore;

use crate::config::BackendConfig;
use crate::crypto::{
    create_totp_enrollment, encrypt_secret, generate_recovery_codes, hash_password,
    load_master_key, random_token, sha256_hex,
};
use crate::db::{self, AuditEntry, Db};
use crate::error::BackendError;
use crate::timeutil::{after_secs, format_ts, now_rfc3339, now_utc};

static PASSWORD_SEMAPHORE: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(2)));

fn password_semaphore() -> Arc<Semaphore> {
    Arc::clone(&PASSWORD_SEMAPHORE)
}

/// Run a CPU-heavy password operation on the blocking pool with a global
/// concurrency cap of 2 (D-07).
pub(crate) async fn password_task<T, F>(f: F) -> Result<T, BackendError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, BackendError> + Send + 'static,
{
    let sem = password_semaphore();
    let permit = sem
        .acquire_owned()
        .await
        .map_err(|_| BackendError::internal("password semaphore closed"))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        f()
    })
    .await
    .map_err(|e| BackendError::internal(format!("password task failed: {e}")))?
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminCreated {
    pub user_id: String,
    pub username: String,
    pub role: String,
    pub totp_secret_base32: String,
    pub otpauth_url: String,
    pub recovery_codes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TokenCreated {
    pub id: String,
    pub username: String,
    pub name: String,
    pub token: String,
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminUser {
    pub id: String,
    pub username: String,
    pub role: String,
}

#[derive(Debug, Clone)]
pub(crate) struct UserRow {
    pub id: String,
    pub username: String,
    pub password_hash: String,
    pub role: String,
}

impl UserRow {
    pub fn admin_user(&self) -> AdminUser {
        AdminUser {
            id: self.id.clone(),
            username: self.username.clone(),
            role: self.role.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SessionLookup {
    pub session_id: String,
    pub csrf_hash: String,
    pub expires_at: String,
    pub user: UserRow,
}

#[derive(Debug, Clone)]
pub(crate) struct TokenLookup {
    pub token_id: String,
    pub expires_at: Option<String>,
    pub user: UserRow,
}

#[derive(Debug, Clone)]
pub(crate) struct SecretRow {
    pub key_id: String,
    pub ciphertext: Vec<u8>,
    pub nonce: Vec<u8>,
    pub format_version: u32,
}

pub(crate) fn totp_aad(user_id: &str) -> Vec<u8> {
    format!("lieshees:user:{user_id}:totp").into_bytes()
}

pub(crate) fn validate_username(username: &str) -> Result<(), BackendError> {
    if !(3..=64).contains(&username.len()) {
        return Err(BackendError::Validation(
            "username must be between 3 and 64 characters".into(),
        ));
    }
    if !username
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-')
    {
        return Err(BackendError::Validation(
            "username may only contain ASCII alphanumerics, '.', '_' and '-'".into(),
        ));
    }
    Ok(())
}

pub(crate) fn validate_password(password: &str) -> Result<(), BackendError> {
    if password.chars().count() < 12 {
        return Err(BackendError::Validation(
            "password must be at least 12 characters".into(),
        ));
    }
    if password.len() > 1024 {
        return Err(BackendError::Validation("password is too long".into()));
    }
    Ok(())
}

pub async fn create_admin(
    config: &BackendConfig,
    username: &str,
    password: &str,
) -> Result<AdminCreated, BackendError> {
    config
        .validate()
        .map_err(|e| BackendError::Config(e.to_string()))?;
    validate_username(username)?;
    validate_password(password)?;
    let master_key = load_master_key(&config.master_key_path)?;
    let db = Arc::new(Db::open(&config.db_path)?);

    let memory = config.argon2_memory_kib;
    let iterations = config.argon2_iterations;
    let parallelism = config.argon2_parallelism;
    let password_owned = password.to_owned();
    let password_hash =
        password_task(move || hash_password(&password_owned, memory, iterations, parallelism))
            .await?;

    let enrollment = create_totp_enrollment(username)?;
    let recovery_codes = generate_recovery_codes()?;
    let user_id = uuid::Uuid::new_v4().to_string();
    let aad = totp_aad(&user_id);
    let encrypted = encrypt_secret(
        &master_key,
        &config.master_key_id,
        &aad,
        &enrollment.secret_bytes,
    )?;
    let totp_base32 = enrollment.secret_base32.clone();
    let otpauth_url = enrollment.otpauth_url.clone();
    let created_at = now_rfc3339();

    let username_owned = username.to_owned();
    let recovery_hashes: Vec<(String, String)> = recovery_codes
        .iter()
        .map(|code| {
            (
                uuid::Uuid::new_v4().to_string(),
                sha256_hex(code.as_bytes()),
            )
        })
        .collect();
    let user_id_for_tx = user_id.clone();
    let password_hash_for_tx = password_hash;
    let role = "admin".to_owned();
    let recovery_codes_for_response = recovery_codes;

    db.run(move |conn| {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM users WHERE username = ?1",
                [&username_owned],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_some() {
            return Err(BackendError::Conflict(format!(
                "user '{username_owned}' already exists"
            )));
        }
        tx.execute(
            "INSERT INTO users (id, username, password_hash, role, last_totp_step, created_at)
             VALUES (?1, ?2, ?3, ?4, NULL, ?5)",
            params![
                user_id_for_tx,
                username_owned,
                password_hash_for_tx,
                role,
                created_at
            ],
        )?;
        tx.execute(
            "INSERT INTO secrets (id, user_id, type, key_id, ciphertext, nonce, format_version, created_at)
             VALUES (?1, ?2, 'totp_secret', ?3, ?4, ?5, ?6, ?7)",
            params![
                uuid::Uuid::new_v4().to_string(),
                user_id_for_tx,
                encrypted.key_id,
                encrypted.ciphertext,
                encrypted.nonce.as_slice(),
                encrypted.format_version,
                created_at
            ],
        )?;
        for (id, code_hash) in &recovery_hashes {
            tx.execute(
                "INSERT INTO recovery_codes (id, user_id, code_hash, used_at, created_at)
                 VALUES (?1, ?2, ?3, NULL, ?4)",
                params![id, user_id_for_tx, code_hash, created_at],
            )?;
        }
        db::insert_audit(
            &tx,
            &AuditEntry {
                actor_id: Some(&user_id_for_tx),
                action: "admin.create",
                target: Some(&user_id_for_tx),
                outcome: "success",
                policy_version: None,
                details: Some(&json!({"username": username_owned, "role": "admin"})),
            },
        )?;
        tx.commit()?;
        Ok(())
    })
    .await?;

    Ok(AdminCreated {
        user_id,
        username: username.to_owned(),
        role: "admin".into(),
        totp_secret_base32: totp_base32,
        otpauth_url,
        recovery_codes: recovery_codes_for_response,
    })
}

pub async fn create_token(
    config: &BackendConfig,
    username: &str,
    name: &str,
    expires_in_days: Option<u32>,
) -> Result<TokenCreated, BackendError> {
    config
        .validate()
        .map_err(|e| BackendError::Config(e.to_string()))?;
    let name = name.trim();
    if name.is_empty() || name.len() > 100 {
        return Err(BackendError::Validation(
            "token name must be between 1 and 100 characters".into(),
        ));
    }
    if let Some(days) = expires_in_days {
        if !(1..=3650).contains(&days) {
            return Err(BackendError::Validation(
                "expires_in_days must be between 1 and 3650".into(),
            ));
        }
    }
    let db = Arc::new(Db::open(&config.db_path)?);
    let token = format!("lsh_{}", random_token(32)?);
    let token_hash = sha256_hex(token.as_bytes());
    let token_id = uuid::Uuid::new_v4().to_string();
    let now = now_utc();
    let created_at = format_ts(now);
    let expires_at = expires_in_days
        .map(|days| after_secs(now, u64::from(days) * 86_400))
        .map(format_ts);

    let username_owned = username.to_owned();
    let name_owned = name.to_owned();
    let token_id_tx = token_id.clone();
    let expires_at_tx = expires_at.clone();
    let created_at_tx = created_at.clone();
    let token_hash_tx = token_hash;

    db.run(move |conn| {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let user_id: String = tx
            .query_row(
                "SELECT id FROM users WHERE username = ?1",
                [&username_owned],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| BackendError::NotFound(format!("user '{username_owned}' not found")))?;
        tx.execute(
            "INSERT INTO api_tokens (id, user_id, name, token_hash, created_at, expires_at, last_used_at, revoked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, NULL)",
            params![
                token_id_tx,
                user_id,
                name_owned,
                token_hash_tx,
                created_at_tx,
                expires_at_tx
            ],
        )?;
        db::insert_audit(
            &tx,
            &AuditEntry {
                actor_id: Some(&user_id),
                action: "token.create",
                target: Some(&token_id_tx),
                outcome: "success",
                policy_version: None,
                details: Some(&json!({"name": name_owned, "expires_at": expires_at_tx})),
            },
        )?;
        tx.commit()?;
        Ok(())
    })
    .await?;

    Ok(TokenCreated {
        id: token_id,
        username: username.to_owned(),
        name: name.to_owned(),
        token,
        expires_at,
    })
}

pub(crate) fn load_user_by_username(
    conn: &Connection,
    username: &str,
) -> rusqlite::Result<Option<UserRow>> {
    conn.query_row(
        "SELECT id, username, password_hash, role
         FROM users WHERE username = ?1",
        [username],
        |row| {
            Ok(UserRow {
                id: row.get(0)?,
                username: row.get(1)?,
                password_hash: row.get(2)?,
                role: row.get(3)?,
            })
        },
    )
    .optional()
}

pub(crate) fn load_session(
    conn: &Connection,
    token_hash: &str,
    now: &str,
) -> rusqlite::Result<Option<SessionLookup>> {
    conn.query_row(
        "SELECT s.id, s.csrf_hash, s.expires_at, u.id, u.username, u.password_hash, u.role
         FROM sessions s
         JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = ?1 AND s.expires_at > ?2",
        params![token_hash, now],
        |row| {
            Ok(SessionLookup {
                session_id: row.get(0)?,
                csrf_hash: row.get(1)?,
                expires_at: row.get(2)?,
                user: UserRow {
                    id: row.get(3)?,
                    username: row.get(4)?,
                    password_hash: row.get(5)?,
                    role: row.get(6)?,
                },
            })
        },
    )
    .optional()
}

pub(crate) fn load_token(
    conn: &Connection,
    token_hash: &str,
    now: &str,
) -> rusqlite::Result<Option<TokenLookup>> {
    let found = conn
        .query_row(
            "SELECT t.id, t.expires_at, u.id, u.username, u.password_hash, u.role
             FROM api_tokens t
             JOIN users u ON u.id = t.user_id
             WHERE t.token_hash = ?1
               AND t.revoked_at IS NULL
               AND (t.expires_at IS NULL OR t.expires_at > ?2)",
            params![token_hash, now],
            |row| {
                Ok(TokenLookup {
                    token_id: row.get(0)?,
                    expires_at: row.get(1)?,
                    user: UserRow {
                        id: row.get(2)?,
                        username: row.get(3)?,
                        password_hash: row.get(4)?,
                        role: row.get(5)?,
                    },
                })
            },
        )
        .optional()?;
    if let Some(lookup) = &found {
        let _ = conn.execute(
            "UPDATE api_tokens SET last_used_at = ?1 WHERE id = ?2",
            params![now, lookup.token_id],
        );
    }
    Ok(found)
}

pub(crate) fn load_totp_secret(
    conn: &Connection,
    user_id: &str,
) -> rusqlite::Result<Option<SecretRow>> {
    conn.query_row(
        "SELECT key_id, ciphertext, nonce, format_version
         FROM secrets
         WHERE user_id = ?1 AND type = 'totp_secret'
         ORDER BY created_at DESC, rowid DESC
         LIMIT 1",
        [user_id],
        |row| {
            Ok(SecretRow {
                key_id: row.get(0)?,
                ciphertext: row.get(1)?,
                nonce: row.get(2)?,
                format_version: row.get(3)?,
            })
        },
    )
    .optional()
}
