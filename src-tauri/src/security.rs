use std::time::{Duration, Instant};

use rand::RngCore;
use sha2::{Digest, Sha256};

const AUTH_FREE_ATTEMPTS: u32 = 5;
const AUTH_BASE_LOCK_SECONDS: u64 = 15;
const AUTH_MAX_LOCK_SECONDS: u64 = 300;

/// Tracks consecutive failed password attempts and applies exponential backoff.
#[derive(Default)]
pub struct AuthThrottle {
    failures: u32,
    blocked_until: Option<Instant>,
}

impl AuthThrottle {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn blocked_for(&self, now: Instant) -> Option<Duration> {
        let until = self.blocked_until?;
        (now < until).then(|| until - now)
    }

    pub fn record_failure(&mut self, now: Instant) {
        self.failures = self.failures.saturating_add(1);
        if self.failures >= AUTH_FREE_ATTEMPTS {
            let exponent = (self.failures - AUTH_FREE_ATTEMPTS).min(5);
            let seconds = (AUTH_BASE_LOCK_SECONDS.saturating_mul(1_u64 << exponent))
                .min(AUTH_MAX_LOCK_SECONDS);
            self.blocked_until = Some(now + Duration::from_secs(seconds));
        }
    }

    pub fn record_success(&mut self) {
        self.failures = 0;
        self.blocked_until = None;
    }
}

pub fn random_token(bytes: usize) -> String {
    let mut data = vec![0_u8; bytes];
    rand::thread_rng().fill_bytes(&mut data);
    hex::encode(data)
}

pub fn sha256_hex(input: &[u8]) -> String {
    hex::encode(Sha256::digest(input))
}

pub fn hash_password(password: &str, salt: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(b":");
    hasher.update(password.as_bytes());
    let mut digest = hasher.finalize();
    for _ in 0..50_000 {
        let mut round = Sha256::new();
        round.update(digest);
        round.update(salt.as_bytes());
        digest = round.finalize();
    }
    hex::encode(digest)
}

pub fn constant_time_eq(left: &str, right: &str) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.as_bytes()
        .iter()
        .zip(right.as_bytes())
        .fold(0_u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

pub fn safe_header_value(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !matches!(ch, '\r' | '\n' | '\0'))
        .collect::<String>()
        .replace('"', "%22")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_password_is_deterministic_for_same_salt_and_differs_across_salts() {
        let first = hash_password("secret", "salt-a");
        let second = hash_password("secret", "salt-a");
        let other = hash_password("secret", "salt-b");
        assert_eq!(first, second);
        assert_ne!(first, other);
        assert_ne!(first, hash_password("secreT", "salt-a"));
        assert_eq!(first.len(), 64);
    }

    #[test]
    fn constant_time_eq_matches_only_identical_values() {
        assert!(constant_time_eq("abc", "abc"));
        assert!(!constant_time_eq("abc", "abd"));
        assert!(!constant_time_eq("abc", "abcd"));
        assert!(!constant_time_eq("", "a"));
    }

    #[test]
    fn safe_header_value_strips_control_characters_and_quotes() {
        assert_eq!(safe_header_value("a\"b\r\nc\0d"), "a%22bcd");
    }

    #[test]
    fn auth_throttle_allows_first_failures_then_blocks_with_backoff() {
        let now = Instant::now();
        let mut throttle = AuthThrottle::new();
        for _ in 0..AUTH_FREE_ATTEMPTS {
            assert!(throttle.blocked_for(now).is_none());
            throttle.record_failure(now);
        }
        assert!(throttle.blocked_for(now).is_some());
        let first_lock = throttle.blocked_for(now).unwrap();
        assert!(first_lock > Duration::from_secs(0));
        assert!(throttle
            .blocked_for(now + Duration::from_secs(600))
            .is_none());

        // A further failure after the lockout escalates the delay.
        throttle.record_failure(now);
        let second_lock = throttle.blocked_for(now).unwrap();
        assert!(second_lock > first_lock);
    }

    #[test]
    fn auth_throttle_success_resets_failures() {
        let now = Instant::now();
        let mut throttle = AuthThrottle::new();
        for _ in 0..6 {
            throttle.record_failure(now);
        }
        assert!(throttle.blocked_for(now).is_some());
        throttle.record_success();
        assert!(throttle.blocked_for(now).is_none());
        for _ in 0..AUTH_FREE_ATTEMPTS - 1 {
            throttle.record_failure(now);
        }
        // Failures counted from zero again, so the free attempts are available.
        assert!(throttle.blocked_for(now).is_none());
    }
}
