use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Algorithm, Argon2, Params, Version,
};
use rand_core::OsRng;
use thiserror::Error;

const MIN_PIN_LEN: usize = 4;
const MAX_PIN_LEN: usize = 32;

#[derive(Debug, Error)]
pub enum PinError {
    #[error("PIN must be between {MIN_PIN_LEN} and {MAX_PIN_LEN} characters")]
    InvalidLength,
    #[error("PIN cannot contain leading or trailing whitespace")]
    InvalidWhitespace,
    #[error("failed to hash PIN: {0}")]
    HashFailed(String),
    #[error("invalid parent PIN")]
    InvalidPin,
    #[error("parent PIN required for this action")]
    PinRequired,
    #[error("too many failed PIN attempts; please wait {0} seconds")]
    RateLimited(u64),
}

fn argon2_instance() -> Argon2<'static> {
    // Balanced Argon2id parameters: strong offline resistance while fast on laptops.
    let params = Params::new(19_456, 2, 1, None).unwrap_or_default();
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

pub fn validate_pin_format(pin: &str) -> Result<(), PinError> {
    if pin.trim() != pin {
        return Err(PinError::InvalidWhitespace);
    }
    let len = pin.chars().count();
    if !(MIN_PIN_LEN..=MAX_PIN_LEN).contains(&len) {
        return Err(PinError::InvalidLength);
    }
    Ok(())
}

pub fn hash_pin(pin: &str) -> Result<String, PinError> {
    validate_pin_format(pin)?;
    let salt = SaltString::generate(&mut OsRng);
    let hash = argon2_instance()
        .hash_password(pin.as_bytes(), &salt)
        .map_err(|e| PinError::HashFailed(e.to_string()))?;
    Ok(hash.to_string())
}

pub fn verify_pin(pin: &str, stored_hash: &str) -> Result<bool, PinError> {
    let parsed =
        PasswordHash::new(stored_hash).map_err(|e| PinError::HashFailed(e.to_string()))?;
    Ok(argon2_instance()
        .verify_password(pin.as_bytes(), &parsed)
        .is_ok())
}

#[derive(Debug, Default)]
pub struct PinGuard {
    failed_attempts: u32,
    locked_until: Option<std::time::Instant>,
}

impl PinGuard {
    pub fn check_and_verify(
        &mut self,
        stored_hash: Option<&str>,
        provided_pin: Option<&str>,
    ) -> Result<(), PinError> {
        let Some(hash) = stored_hash else {
            return Ok(());
        };

        let now = std::time::Instant::now();
        if let Some(until) = self.locked_until {
            if now < until {
                let secs = (until - now).as_secs().max(1);
                return Err(PinError::RateLimited(secs));
            }
            self.locked_until = None;
        }

        let pin = provided_pin.ok_or(PinError::PinRequired)?;
        if verify_pin(pin, hash)? {
            self.failed_attempts = 0;
            self.locked_until = None;
            Ok(())
        } else {
            self.failed_attempts = self.failed_attempts.saturating_add(1);
            if self.failed_attempts >= 5 {
                let cooldown = std::time::Duration::from_secs(30);
                self.locked_until = Some(now + cooldown);
                self.failed_attempts = 0;
            }
            Err(PinError::InvalidPin)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_and_verify_roundtrip() {
        let hash = hash_pin("2468").expect("hash should succeed");
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_pin("2468", &hash).unwrap());
        assert!(!verify_pin("1234", &hash).unwrap());
    }

    #[test]
    fn rejects_short_or_padded_pin() {
        assert!(matches!(hash_pin("123"), Err(PinError::InvalidLength)));
        assert!(matches!(hash_pin(" 1234"), Err(PinError::InvalidWhitespace)));
    }

    #[test]
    fn pin_guard_locks_after_five_failures() {
        let hash = hash_pin("9876").unwrap();
        let mut guard = PinGuard::default();
        for _ in 0..5 {
            assert!(matches!(
                guard.check_and_verify(Some(&hash), Some("0000")),
                Err(PinError::InvalidPin)
            ));
        }
        assert!(matches!(
            guard.check_and_verify(Some(&hash), Some("9876")),
            Err(PinError::RateLimited(_))
        ));
    }

    #[test]
    fn pin_guard_allows_when_no_pin_configured() {
        let mut guard = PinGuard::default();
        assert!(guard.check_and_verify(None, None).is_ok());
    }
}
