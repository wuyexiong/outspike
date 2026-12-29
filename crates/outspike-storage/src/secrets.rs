use crate::{
    StorageError, StorageResult,
    paths::{APP_IDENTIFIER, AppPaths},
};
use aws_lc_rs::{
    aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    hkdf,
    rand::{SecureRandom as _, SystemRandom},
};
use base64::Engine as _;
use std::{
    io::Write as _,
    path::Path,
    sync::{Mutex, OnceLock},
};

static VAULT_IO_LOCK: Mutex<()> = Mutex::new(());

pub const KEYRING_SERVICE: &str = APP_IDENTIFIER;
pub const YOUTUBE_API_KEY_ACCOUNT: &str = "youtube_api_key";

/// Optional environment variable override for zero-disk API key injection (e.g. `op run` / shell env).
pub const ENV_YOUTUBE_API_KEY: &str = "OUTSPIKE_YOUTUBE_API_KEY";

/// Versioned envelope prefix for machine-bound AES-256-GCM encrypted `0600` secret files.
pub const VAULT_ENVELOPE_PREFIX: &str = "outspike-aead-v1:";

const VAULT_HKDF_SALT: &[u8] = b"outspike.secret-vault.v1.salt.2026";
const VAULT_HKDF_INFO: &[u8] = b"outspike:secret-vault:v1:aes-256-gcm:key";
const VAULT_AEAD_AAD: &[u8] = b"outspike:secret-vault:v1:com.outspike.app:youtube_api_key";

/// Indicates which credential backend supplied the active YouTube Data API v3 key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretSource {
    /// Provided via `OUTSPIKE_YOUTUBE_API_KEY` environment variable (in-memory only, never written to disk).
    Environment,
    /// Stored in Windows Credential Manager (DPAPI) or Linux Freedesktop Secret Service.
    OsKeyring,
    /// Stored in the machine-bound AES-256-GCM encrypted `0600` local vault file.
    EncryptedLocalFile,
}

struct Aes256KeyLen;

impl hkdf::KeyType for Aes256KeyLen {
    fn len(&self) -> usize {
        32
    }
}

/// Reads a trimmed, non-empty API key from `OUTSPIKE_YOUTUBE_API_KEY` if configured.
pub fn env_youtube_api_key() -> Option<String> {
    std::env::var(ENV_YOUTUBE_API_KEY)
        .ok()
        .map(|val| val.trim().to_owned())
        .filter(|val| !val.is_empty())
}

/// Returns `true` when `OUTSPIKE_YOUTUBE_API_KEY` is currently set to a non-empty value.
pub fn is_env_youtube_api_key_active() -> bool {
    env_youtube_api_key().is_some()
}

#[cfg(any(target_os = "macos", test))]
fn parse_macos_ioreg_uuid(stdout: &str) -> Option<String> {
    for line in stdout.lines() {
        if !line.contains("IOPlatformUUID") {
            continue;
        }
        let (_, rhs) = line.split_once('=')?;
        let trimmed = rhs.trim().trim_matches('"').trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    None
}

#[cfg(any(target_os = "windows", test))]
fn parse_windows_machine_guid(stdout: &str) -> Option<String> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        if !trimmed.to_ascii_lowercase().starts_with("machineguid") {
            continue;
        }
        if let Some(value) = trimmed.split_whitespace().last()
            && !value.is_empty()
            && !value.eq_ignore_ascii_case("REG_SZ")
        {
            return Some(value.to_owned());
        }
    }
    None
}

fn detect_hardware_machine_id() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        use outspike_core::configure_hidden_command;
        use std::process::Command;

        let mut cmd = Command::new("/usr/sbin/ioreg");
        cmd.args(["-rd1", "-c", "IOPlatformExpertDevice"]);
        configure_hidden_command(&mut cmd);
        let output = cmd.output().ok()?;
        if !output.status.success() {
            return None;
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        parse_macos_ioreg_uuid(&stdout)
    }

    #[cfg(target_os = "linux")]
    {
        for candidate in ["/etc/machine-id", "/var/lib/dbus/machine-id"] {
            if let Ok(raw) = std::fs::read_to_string(candidate) {
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_owned());
                }
            }
        }
        None
    }

    #[cfg(target_os = "windows")]
    {
        use outspike_core::configure_hidden_command;
        use std::process::Command;

        let reg_bin = std::env::var_os("SystemRoot").map_or_else(
            || std::path::PathBuf::from(r"C:\Windows\System32\reg.exe"),
            |root| std::path::PathBuf::from(root).join(r"System32\reg.exe"),
        );
        let mut cmd = Command::new(reg_bin);
        cmd.args([
            "query",
            r"HKLM\SOFTWARE\Microsoft\Cryptography",
            "/v",
            "MachineGuid",
        ]);
        configure_hidden_command(&mut cmd);
        let output = cmd.output().ok()?;
        if !output.status.success() {
            return None;
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        parse_windows_machine_guid(&stdout)
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        None
    }
}

/// Resolves the canonical OS account name across interactive shells, desktop LaunchServices/Explorer,
/// `cron`/`launchd`/`systemd`, and Git Bash/MSYS2 (`USER` / `LOGNAME` / `USERNAME` / home dir basename).
fn resolve_os_account_name(vars: &[&str], home_vars: &[&str]) -> Option<String> {
    for &var in vars {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    for &home_var in home_vars {
        if let Ok(val) = std::env::var(home_var)
            && let Some(name) = Path::new(val.trim()).file_name().and_then(|s| s.to_str())
        {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn format_canonical_user_identity_for_os(account: Option<&str>, is_windows: bool) -> String {
    let Some(raw) = account.map(str::trim).filter(|s| !s.is_empty()) else {
        return "default-user".to_owned();
    };
    if is_windows {
        format!("USERNAME={raw}")
    } else {
        format!("USER={raw}")
    }
}

/// Environment-variable-agnostic user identity normalization that remains 100% wire-compatible
/// with v0.1.1--v0.2.1 desktop bundles (`USER=<name>` on Unix, `USERNAME=<name>` on Windows)
/// while decrypting identically under `cron`, `launchd`, `systemd`, or Git Bash / MSYS2.
fn detect_canonical_user_identity() -> String {
    let (vars, home_vars): (&[&str], &[&str]) = if cfg!(windows) {
        (&["USERNAME", "USER", "LOGNAME"], &["USERPROFILE", "HOME"])
    } else {
        (&["USER", "LOGNAME", "USERNAME"], &["HOME", "USERPROFILE"])
    };
    let account = resolve_os_account_name(vars, home_vars);
    format_canonical_user_identity_for_os(account.as_deref(), cfg!(windows))
}

fn detect_legacy_local_user_identity() -> String {
    for var in ["USER", "USERNAME", "LOGNAME", "HOME", "USERPROFILE"] {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return format!("{var}={trimmed}");
            }
        }
    }
    "default-user".to_owned()
}

fn format_ikm_for_user_token(hw: &str, user_token: &str) -> Vec<u8> {
    format!(
        "outspike:ikm:v1|os={}|hw={hw}|user={user_token}",
        std::env::consts::OS
    )
    .into_bytes()
}

fn cached_hardware_machine_id() -> &'static str {
    static HW_ID: OnceLock<String> = OnceLock::new();
    HW_ID
        .get_or_init(|| detect_hardware_machine_id().unwrap_or_else(|| "fallback-host".to_owned()))
        .as_str()
}

fn machine_binding_material() -> &'static [u8] {
    static MATERIAL: OnceLock<Vec<u8>> = OnceLock::new();
    MATERIAL
        .get_or_init(|| {
            let hw = cached_hardware_machine_id();
            let user = detect_canonical_user_identity();
            format_ikm_for_user_token(hw, &user)
        })
        .as_slice()
}

/// Fallback key-material candidates covering:
/// 1. Transitional bare-account envelopes (`user=<account>` / `user=<account_lower>`),
/// 2. Case-folded Windows `USERNAME=<account_lower>` envelopes,
/// 3. Pre-v0.2.2 raw env-order envelopes (`{first_var}={val}`, e.g. Git Bash `USER=` or `HOME=`).
fn fallback_machine_binding_materials() -> &'static [Vec<u8>] {
    static FALLBACKS: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    FALLBACKS
        .get_or_init(|| {
            let hw = cached_hardware_machine_id().to_owned();
            let primary = machine_binding_material();
            let (vars, home_vars): (&[&str], &[&str]) = if cfg!(windows) {
                (&["USERNAME", "USER", "LOGNAME"], &["USERPROFILE", "HOME"])
            } else {
                (&["USER", "LOGNAME", "USERNAME"], &["HOME", "USERPROFILE"])
            };

            let mut candidates: Vec<Vec<u8>> = Vec::with_capacity(4);
            let mut push_unique = |token: &str| {
                let ikm = format_ikm_for_user_token(&hw, token);
                if ikm.as_slice() != primary && !candidates.contains(&ikm) {
                    candidates.push(ikm);
                }
            };

            if let Some(account) = resolve_os_account_name(vars, home_vars) {
                let lower = account.to_ascii_lowercase();
                push_unique(&account);
                push_unique(&lower);
                let lower_prefixed =
                    format_canonical_user_identity_for_os(Some(&lower), cfg!(windows));
                push_unique(&lower_prefixed);
            }
            push_unique(&detect_legacy_local_user_identity());
            candidates
        })
        .as_slice()
}

fn derive_aead_key(key_material: &[u8]) -> StorageResult<LessSafeKey> {
    let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, VAULT_HKDF_SALT);
    let prk = salt.extract(key_material);
    let info = [VAULT_HKDF_INFO];
    let okm = prk
        .expand(&info, Aes256KeyLen)
        .map_err(|_| StorageError::Crypto("HKDF-SHA256 key expansion failed".to_owned()))?;
    let mut key_bytes = [0u8; 32];
    okm.fill(&mut key_bytes)
        .map_err(|_| StorageError::Crypto("HKDF-SHA256 key fill failed".to_owned()))?;
    let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes)
        .map_err(|_| StorageError::Crypto("AES-256-GCM key initialization failed".to_owned()))?;
    Ok(LessSafeKey::new(unbound))
}

fn encrypt_secret_with_key_material(secret: &str, key_material: &[u8]) -> StorageResult<String> {
    let key = derive_aead_key(key_material)?;
    let rng = SystemRandom::new();
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rng.fill(&mut nonce_bytes)
        .map_err(|_| StorageError::Crypto("CSPRNG nonce generation failed".to_owned()))?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let mut in_out = secret.as_bytes().to_vec();
    key.seal_in_place_append_tag(nonce, Aad::from(VAULT_AEAD_AAD), &mut in_out)
        .map_err(|_| StorageError::Crypto("AES-256-GCM sealing failed".to_owned()))?;

    let mut payload = Vec::with_capacity(NONCE_LEN + in_out.len());
    payload.extend_from_slice(&nonce_bytes);
    payload.extend_from_slice(&in_out);
    let encoded = base64::engine::general_purpose::STANDARD.encode(payload);
    Ok(format!("{VAULT_ENVELOPE_PREFIX}{encoded}"))
}

fn decrypt_secret_with_key_material(raw: &str, key_material: &[u8]) -> StorageResult<String> {
    let trimmed = raw.trim();
    let Some(encoded) = trimmed.strip_prefix(VAULT_ENVELOPE_PREFIX) else {
        return Err(StorageError::Crypto(
            "secret payload missing AEAD envelope prefix".to_owned(),
        ));
    };

    let mut decoded = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|err| StorageError::Crypto(format!("invalid base64 secret payload: {err}")))?;

    if decoded.len() <= NONCE_LEN + AES_256_GCM.tag_len() {
        return Err(StorageError::Crypto(
            "encrypted secret payload is truncated".to_owned(),
        ));
    }

    let nonce_bytes: [u8; NONCE_LEN] = decoded[..NONCE_LEN]
        .try_into()
        .map_err(|_| StorageError::Crypto("invalid AEAD nonce length".to_owned()))?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let key = derive_aead_key(key_material)?;

    let ciphertext_and_tag = &mut decoded[NONCE_LEN..];
    let plaintext = key
        .open_in_place(nonce, Aad::from(VAULT_AEAD_AAD), ciphertext_and_tag)
        .map_err(|_| {
            StorageError::Crypto(
                "unable to decrypt local secret vault (file corrupted or copied from another machine)"
                    .to_owned(),
            )
        })?;

    let secret = std::str::from_utf8(plaintext)
        .map_err(|err| StorageError::Crypto(format!("decrypted secret is not valid UTF-8: {err}")))?
        .trim()
        .to_owned();
    if secret.is_empty() {
        return Err(StorageError::SecretNotFound);
    }
    Ok(secret)
}

fn write_encrypted_secret_file(path: &Path, secret: &str) -> StorageResult<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        let parent_existed = parent.exists();
        std::fs::create_dir_all(parent)?;
        #[cfg(unix)]
        if !parent_existed {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
        #[cfg(not(unix))]
        let _ = parent_existed;
    }

    let envelope = encrypt_secret_with_key_material(secret.trim(), machine_binding_material())?;

    #[cfg(unix)]
    let opts = {
        use atomic_write_file::unix::OpenOptionsExt as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        let mut opts = atomic_write_file::OpenOptions::new();
        opts.mode(0o600);
        opts.preserve_mode(false);
        opts
    };
    #[cfg(not(unix))]
    let opts = atomic_write_file::OpenOptions::new();
    let mut file = opts.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        file.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(envelope.as_bytes())?;
    file.write_all(b"\n")?;
    file.commit()?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }

    Ok(())
}

fn read_encrypted_secret_file(path: &Path) -> StorageResult<String> {
    if !path.exists() {
        return Err(StorageError::SecretNotFound);
    }
    let content = std::fs::read_to_string(path)?;
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err(StorageError::SecretNotFound);
    }

    if trimmed.starts_with(VAULT_ENVELOPE_PREFIX) {
        let primary_err =
            match decrypt_secret_with_key_material(trimmed, machine_binding_material()) {
                Ok(secret) => return Ok(secret),
                Err(err) => err,
            };
        // Seamless auto-healing migration from transitional bare-user or pre-v0.2.2 env-order HKDF bindings
        // back into the canonical v0.2.x-compatible `USER=<name>` / `USERNAME=<name>` envelope.
        for candidate in fallback_machine_binding_materials() {
            if let Ok(legacy_secret) = decrypt_secret_with_key_material(trimmed, candidate) {
                let _ = write_encrypted_secret_file(path, &legacy_secret);
                return Ok(legacy_secret);
            }
        }
        return Err(primary_err);
    }

    if trimmed.starts_with("outspike-aead-") {
        return Err(StorageError::Crypto(
            "unsupported future secret vault envelope version".to_owned(),
        ));
    }
    if trimmed.len() > 256 || !trimmed.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(StorageError::Crypto(
            "unrecognized local secret vault file format".to_owned(),
        ));
    }

    // Seamless one-time upgrade for legacy pre-v0.1.1 plaintext isolated `.youtube_api_key` files.
    let _ = write_encrypted_secret_file(path, trimmed);
    Ok(trimmed.to_owned())
}

fn delete_encrypted_secret_file(path: &Path) -> StorageResult<()> {
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn should_use_os_keyring(paths: &AppPaths) -> bool {
    !paths.uses_local_secret_file()
}

/// Writes the YouTube Data API v3 Key to:
/// - macOS: machine-bound AES-256-GCM encrypted `0600` local vault file (zero Keychain ACL prompts for unsigned/ad-hoc builds).
/// - Windows / Linux: OS Credential Vault (`Windows Credential Manager` / `Linux Secret Service`), falling back to the
///   AES-256-GCM encrypted `0600` local file when isolated (`OUTSPIKE_CONFIG_DIR`) or when Secret Service is unavailable.
pub fn write_youtube_api_key_with_paths(paths: &AppPaths, api_key: &str) -> StorageResult<()> {
    let trimmed = api_key.trim();
    if trimmed.is_empty() {
        return Err(StorageError::Validation(
            "YouTube Data API Key cannot be empty".to_owned(),
        ));
    }

    let _guard = VAULT_IO_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let fallback_path = paths.fallback_secret_file_path();

    #[cfg(not(target_os = "macos"))]
    if should_use_os_keyring(paths) {
        match keyring::Entry::new(KEYRING_SERVICE, YOUTUBE_API_KEY_ACCOUNT) {
            Ok(entry) => match entry.set_password(trimmed) {
                Ok(()) => {
                    let _ = delete_encrypted_secret_file(&fallback_path);
                    return Ok(());
                }
                Err(err) => {
                    let _ = entry.delete_credential();
                    tracing::warn!(
                        error = %err,
                        "OS keyring unavailable; falling back to AES-256-GCM 0600 local secret vault"
                    );
                }
            },
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "Failed to initialize OS keyring entry; falling back to AES-256-GCM 0600 local secret vault"
                );
            }
        }
    }

    write_encrypted_secret_file(&fallback_path, trimmed)
}

/// Reads the persisted YouTube Data API v3 Key (ignoring `OUTSPIKE_YOUTUBE_API_KEY` env override).
/// Used by Settings hydration so an environment-injected secret is never accidentally persisted to disk.
pub fn read_persisted_youtube_api_key_with_paths(
    paths: &AppPaths,
) -> StorageResult<(String, SecretSource)> {
    let _guard = VAULT_IO_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let fallback_path = paths.fallback_secret_file_path();

    #[cfg(not(target_os = "macos"))]
    if should_use_os_keyring(paths) {
        // If a newer rotation landed in `fallback_path` while Secret Service was locked, prefer
        // `fallback_path` and attempt a seamless migration back into `OsKeyring`.
        if fallback_path.exists()
            && let Ok(secret) = read_encrypted_secret_file(&fallback_path)
        {
            if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, YOUTUBE_API_KEY_ACCOUNT)
                && entry.set_password(&secret).is_ok()
            {
                let _ = delete_encrypted_secret_file(&fallback_path);
                return Ok((secret, SecretSource::OsKeyring));
            }
            return Ok((secret, SecretSource::EncryptedLocalFile));
        }

        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, YOUTUBE_API_KEY_ACCOUNT) {
            match entry.get_password() {
                Ok(secret) if !secret.trim().is_empty() => {
                    return Ok((secret.trim().to_owned(), SecretSource::OsKeyring));
                }
                Ok(_) | Err(keyring::Error::NoEntry) => {}
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        "OS keyring read failed; attempting AES-256-GCM 0600 local secret vault"
                    );
                }
            }
        }
    }

    read_encrypted_secret_file(&fallback_path)
        .map(|secret| (secret, SecretSource::EncryptedLocalFile))
}

/// Reads the active YouTube Data API v3 Key and its source using an explicit optional env override (testable without mutating process env).
pub fn read_youtube_api_key_with_source_and_env(
    paths: &AppPaths,
    env_override: Option<&str>,
) -> StorageResult<(String, SecretSource)> {
    if let Some(raw) = env_override {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return Ok((trimmed.to_owned(), SecretSource::Environment));
        }
    }

    read_persisted_youtube_api_key_with_paths(paths)
}

/// Reads the active YouTube Data API v3 Key and its backing source, honoring `OUTSPIKE_YOUTUBE_API_KEY` first.
pub fn read_youtube_api_key_with_source(paths: &AppPaths) -> StorageResult<(String, SecretSource)> {
    read_youtube_api_key_with_source_and_env(paths, env_youtube_api_key().as_deref())
}

/// Reads the active YouTube Data API v3 Key using an explicit optional env override (testable without mutating process env).
pub fn read_youtube_api_key_with_paths_and_env(
    paths: &AppPaths,
    env_override: Option<&str>,
) -> StorageResult<String> {
    read_youtube_api_key_with_source_and_env(paths, env_override).map(|(secret, _)| secret)
}

/// Reads the active YouTube Data API v3 Key, honoring `OUTSPIKE_YOUTUBE_API_KEY` first,
/// then OS Keyring (Windows/Linux) or the AES-256-GCM `0600` local vault file (macOS / isolated / fallback).
pub fn read_youtube_api_key_with_paths(paths: &AppPaths) -> StorageResult<String> {
    read_youtube_api_key_with_source(paths).map(|(secret, _)| secret)
}

/// Deletes the persisted YouTube Data API v3 Key from OS Keyring (Windows/Linux) and/or the local encrypted vault file.
pub fn delete_youtube_api_key_with_paths(paths: &AppPaths) -> StorageResult<()> {
    let _guard = VAULT_IO_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let fallback_path = paths.fallback_secret_file_path();

    #[cfg(not(target_os = "macos"))]
    if should_use_os_keyring(paths)
        && let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, YOUTUBE_API_KEY_ACCOUNT)
    {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(err) => {
                tracing::warn!(error = %err, "Failed to remove credential from OS keyring");
            }
        }
    }

    delete_encrypted_secret_file(&fallback_path)
}

pub fn write_youtube_api_key(api_key: &str) -> StorageResult<()> {
    let paths = AppPaths::resolve();
    write_youtube_api_key_with_paths(&paths, api_key)
}

pub fn read_youtube_api_key() -> StorageResult<String> {
    let paths = AppPaths::resolve();
    read_youtube_api_key_with_paths(&paths)
}

pub fn delete_youtube_api_key() -> StorageResult<()> {
    let paths = AppPaths::resolve();
    delete_youtube_api_key_with_paths(&paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aead_roundtrip_random_nonce_machine_binding_and_tamper_detection() {
        let machine_a = b"outspike:ikm:v1|os=macos|hw=UUID-MAC-A|user=USER=alice";
        let machine_b = b"outspike:ikm:v1|os=macos|hw=UUID-MAC-B|user=USER=alice";
        let secret = "AIzaSyTestSecretKey_9988776655";

        let c1 = encrypt_secret_with_key_material(secret, machine_a)
            .unwrap_or_else(|e| panic!("first seal failed: {e}"));
        let c2 = encrypt_secret_with_key_material(secret, machine_a)
            .unwrap_or_else(|e| panic!("second seal failed: {e}"));

        assert!(c1.starts_with(VAULT_ENVELOPE_PREFIX));
        assert!(!c1.contains("AIzaSy"));
        assert!(!c1.contains(secret));
        // Fresh random 96-bit nonce guarantees distinct ciphertexts every write
        assert_ne!(c1, c2);

        let dec1 = decrypt_secret_with_key_material(&c1, machine_a)
            .unwrap_or_else(|e| panic!("open c1 failed: {e}"));
        let dec2 = decrypt_secret_with_key_material(&c2, machine_a)
            .unwrap_or_else(|e| panic!("open c2 failed: {e}"));
        assert_eq!(dec1, secret);
        assert_eq!(dec2, secret);

        // Copying ciphertext to a different machine must fail authentication
        let wrong_machine = decrypt_secret_with_key_material(&c1, machine_b);
        assert!(matches!(wrong_machine, Err(StorageError::Crypto(_))));

        // Flipping a byte inside the ciphertext/tag must fail AEAD authentication
        let encoded = c1
            .strip_prefix(VAULT_ENVELOPE_PREFIX)
            .unwrap_or_else(|| panic!("prefix missing"));
        let mut raw_bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .unwrap_or_else(|e| panic!("decode failed: {e}"));
        let last_idx = raw_bytes.len() - 1;
        raw_bytes[last_idx] ^= 0x01;
        let tampered = format!(
            "{VAULT_ENVELOPE_PREFIX}{}",
            base64::engine::general_purpose::STANDARD.encode(raw_bytes)
        );
        let tampered_res = decrypt_secret_with_key_material(&tampered, machine_a);
        assert!(matches!(tampered_res, Err(StorageError::Crypto(_))));
    }

    #[test]
    fn machine_id_parsers_handle_macos_ioreg_and_windows_reg_output() {
        let mac_sample = r#"
+-o Root  <class IORegistryEntry, id 0x100000100, retain 25>
  {
    "IOPlatformUUID" = "9101AE77-4EB1-5BE3-B0D4-473C5D873C5B"
    "model" = <"Mac15,6">
  }
"#;
        assert_eq!(
            parse_macos_ioreg_uuid(mac_sample).as_deref(),
            Some("9101AE77-4EB1-5BE3-B0D4-473C5D873C5B")
        );
        assert_eq!(parse_macos_ioreg_uuid("unrelated output"), None);

        let win_sample = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Cryptography\r\n    MachineGuid    REG_SZ    1a2b3c4d-5e6f-7890-abcd-ef1234567890\r\n";
        assert_eq!(
            parse_windows_machine_guid(win_sample).as_deref(),
            Some("1a2b3c4d-5e6f-7890-abcd-ef1234567890")
        );
        assert_eq!(parse_windows_machine_guid("ERROR: not found"), None);
    }

    #[test]
    fn canonical_user_identity_preserves_v02_prefix_and_heals_bare_account_envelopes() {
        assert_eq!(
            format_canonical_user_identity_for_os(Some("alice"), false),
            "USER=alice"
        );
        assert_eq!(
            format_canonical_user_identity_for_os(Some("Alice"), true),
            "USERNAME=Alice"
        );
        assert_eq!(
            format_canonical_user_identity_for_os(Some("   "), false),
            "default-user"
        );
        assert_eq!(
            format_canonical_user_identity_for_os(None, true),
            "default-user"
        );

        // Simulate a `.youtube_api_key` written by the transitional bare-account IKM (`user=<account>`)
        // and verify `read_encrypted_secret_file` decrypts it and re-seals with canonical `USER=`/`USERNAME=`.
        let (vars, home_vars): (&[&str], &[&str]) = if cfg!(windows) {
            (&["USERNAME", "USER", "LOGNAME"], &["USERPROFILE", "HOME"])
        } else {
            (&["USER", "LOGNAME", "USERNAME"], &["HOME", "USERPROFILE"])
        };
        if let Some(account) = resolve_os_account_name(vars, home_vars) {
            let hw = detect_hardware_machine_id().unwrap_or_else(|| "fallback-host".to_owned());
            let bare_ikm = format_ikm_for_user_token(&hw, &account);
            let temp = tempfile::TempDir::new().unwrap_or_else(|e| panic!("tempdir: {e}"));
            let secret_path = temp.path().join(".youtube_api_key");
            let transitional_env =
                encrypt_secret_with_key_material("AIzaSyBareHealTest77", &bare_ikm)
                    .unwrap_or_else(|e| panic!("seal bare ikm: {e}"));
            std::fs::write(&secret_path, format!("{transitional_env}\n"))
                .unwrap_or_else(|e| panic!("write transitional secret: {e}"));

            let recovered = read_encrypted_secret_file(&secret_path)
                .unwrap_or_else(|e| panic!("auto-heal read failed: {e}"));
            assert_eq!(recovered, "AIzaSyBareHealTest77");

            // After auto-healing, primary v0.2.x-compatible `machine_binding_material()` must open directly!
            let healed_disk = std::fs::read_to_string(&secret_path)
                .unwrap_or_else(|e| panic!("read healed file: {e}"));
            let direct_open =
                decrypt_secret_with_key_material(healed_disk.trim(), machine_binding_material())
                    .unwrap_or_else(|e| {
                        panic!("healed file must open with canonical v0.2 key: {e}")
                    });
            assert_eq!(direct_open, "AIzaSyBareHealTest77");
        }
    }
}
