use base64::{engine::general_purpose::STANDARD, Engine as _};
use hmac::{Hmac, Mac};
use screenbridge_core::signaling::TurnCredentials;
use sha1::Sha1;
use std::{fmt, sync::Arc, time::Duration};
use thiserror::Error;
use zeroize::Zeroizing;

#[derive(Clone)]
pub struct TurnCredentialIssuer {
    urls: Arc<Vec<String>>,
    shared_secret: Arc<Zeroizing<Vec<u8>>>,
    lifetime: Duration,
}

impl fmt::Debug for TurnCredentialIssuer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TurnCredentialIssuer")
            .field("urls", &self.urls)
            .field("shared_secret", &"[redacted]")
            .field("lifetime", &self.lifetime)
            .finish()
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TurnCredentialError {
    #[error("TURN URL list must not be empty")]
    EmptyUrls,
    #[error("TURN shared secret must contain at least 32 bytes")]
    WeakSecret,
    #[error("TURN credential lifetime must be positive")]
    InvalidLifetime,
    #[error("TURN HMAC could not be initialized")]
    InvalidKey,
}

impl TurnCredentialIssuer {
    pub fn new(
        urls: Vec<String>,
        shared_secret: Vec<u8>,
        lifetime: Duration,
    ) -> Result<Self, TurnCredentialError> {
        if urls.is_empty() {
            return Err(TurnCredentialError::EmptyUrls);
        }
        if shared_secret.len() < 32 {
            return Err(TurnCredentialError::WeakSecret);
        }
        if lifetime.is_zero() {
            return Err(TurnCredentialError::InvalidLifetime);
        }
        Ok(Self {
            urls: Arc::new(urls),
            shared_secret: Arc::new(Zeroizing::new(shared_secret)),
            lifetime,
        })
    }

    /// Issues an RFC 5766 REST-style username/password pair that coturn verifies with the same
    /// shared secret. `invite_code` is opaque and short-lived; media does not pass through this API.
    pub fn issue(
        &self,
        invite_code: &str,
        now_unix: u64,
    ) -> Result<TurnCredentials, TurnCredentialError> {
        let expires_at_unix = now_unix.saturating_add(self.lifetime.as_secs());
        let username = format!("{expires_at_unix}:{invite_code}");
        let mut mac = Hmac::<Sha1>::new_from_slice(&self.shared_secret)
            .map_err(|_| TurnCredentialError::InvalidKey)?;
        mac.update(username.as_bytes());
        let credential = STANDARD.encode(mac.finalize().into_bytes());
        Ok(TurnCredentials {
            urls: self.urls.as_ref().clone(),
            username,
            credential,
            expires_at_unix,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issues_short_lived_coturn_credentials_without_returning_the_secret() {
        let issuer = TurnCredentialIssuer::new(
            vec!["turns:turn.example.test:5349?transport=tcp".into()],
            vec![0xA5; 32],
            Duration::from_secs(600),
        )
        .unwrap();
        let credentials = issuer.issue("a4ff-invite", 10_000).unwrap();
        assert_eq!(
            credentials.urls,
            ["turns:turn.example.test:5349?transport=tcp"]
        );
        assert_eq!(credentials.username, "10600:a4ff-invite");
        assert_eq!(credentials.expires_at_unix, 10_600);
        assert!(!credentials.credential.is_empty());
        assert!(!format!("{issuer:?}").contains("a5a5"));
    }

    #[test]
    fn requires_self_hosted_turn_configuration() {
        assert_eq!(
            TurnCredentialIssuer::new(vec![], vec![0xA5; 32], Duration::from_secs(30)).err(),
            Some(TurnCredentialError::EmptyUrls)
        );
        assert_eq!(
            TurnCredentialIssuer::new(
                vec!["turn:localhost".into()],
                vec![0; 16],
                Duration::from_secs(30)
            )
            .err(),
            Some(TurnCredentialError::WeakSecret)
        );
        assert_eq!(
            TurnCredentialIssuer::new(
                vec!["turn:localhost".into()],
                vec![0xA5; 32],
                Duration::ZERO
            )
            .err(),
            Some(TurnCredentialError::InvalidLifetime)
        );
    }
}
