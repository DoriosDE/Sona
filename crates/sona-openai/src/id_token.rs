//! ID-token check after sign-in: RS256 signature from OpenAI's JWKS and the
//! claims iss, aud, exp and nonce. `sub` identifies the account.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::signature::{RsaPublicKeyComponents, RSA_PKCS1_2048_8192_SHA256};
use serde_json::Value;
use sona_core::{Error, Result};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) const ISSUER: &str = "https://auth.openai.com";
const LEEWAY: u64 = 120;
const MAX_TOKEN: usize = 16 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Identity {
    pub subject: String,
}

fn part(segment: &str) -> Result<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(segment).map_err(|_| Error::Protocol)
}

fn json(segment: &str) -> Result<Value> {
    serde_json::from_slice(&part(segment)?).map_err(|_| Error::Protocol)
}

pub(crate) fn verify(token: &str, jwks: &Value, client_id: &str, nonce: &str) -> Result<Identity> {
    if token.len() > MAX_TOKEN {
        return Err(Error::Protocol);
    }
    let mut segments = token.split('.');
    let (Some(head), Some(body), Some(sig), None) = (
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
    ) else {
        return Err(Error::Protocol);
    };
    let header = json(head)?;
    if header["alg"] != "RS256" {
        return Err(Error::Unauthorized);
    }
    let kid = header["kid"].as_str();
    let key = jwks["keys"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|k| k["kty"] == "RSA" && k["use"].as_str().is_none_or(|u| u == "sig"))
        .find(|k| kid.is_none() || k["kid"].as_str() == kid)
        .ok_or(Error::Unauthorized)?;
    let n = part(key["n"].as_str().ok_or(Error::Protocol)?)?;
    let e = part(key["e"].as_str().ok_or(Error::Protocol)?)?;
    RsaPublicKeyComponents { n: &n, e: &e }
        .verify(
            &RSA_PKCS1_2048_8192_SHA256,
            format!("{head}.{body}").as_bytes(),
            &part(sig)?,
        )
        .map_err(|_| Error::Unauthorized)?;

    let claims = json(body)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Protocol)?
        .as_secs();
    let audience = match &claims["aud"] {
        Value::String(a) => a == client_id,
        Value::Array(list) => list.iter().any(|a| a == client_id),
        _ => false,
    };
    let fresh = claims["exp"].as_u64().is_some_and(|exp| exp + LEEWAY > now);
    if claims["iss"] != ISSUER || !audience || !fresh || claims["nonce"] != nonce {
        return Err(Error::Unauthorized);
    }
    let subject = claims["sub"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256)
        .ok_or(Error::Unauthorized)?;
    Ok(Identity {
        subject: subject.to_owned(),
    })
}

#[cfg(test)]
pub(crate) mod testkey {
    //! Test-only RSA key. Signs synthetic ID tokens for the mock sign-in.
    use super::*;
    use ring::{rand::SystemRandom, signature::RsaKeyPair};

    pub fn jwks() -> Value {
        serde_json::from_str(include_str!("../testdata/id_token_test_jwk.json")).unwrap()
    }

    pub fn sign(claims: &Value) -> String {
        let key =
            RsaKeyPair::from_der(include_bytes!("../testdata/id_token_test_key.der")).unwrap();
        let head = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","kid":"test","typ":"JWT"}"#);
        let body = URL_SAFE_NO_PAD.encode(claims.to_string());
        let input = format!("{head}.{body}");
        let mut sig = vec![0; key.public().modulus_len()];
        key.sign(
            &ring::signature::RSA_PKCS1_SHA256,
            &SystemRandom::new(),
            input.as_bytes(),
            &mut sig,
        )
        .unwrap();
        format!("{input}.{}", URL_SAFE_NO_PAD.encode(sig))
    }

    pub fn claims(client: &str, nonce: &str, sub: &str) -> Value {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        serde_json::json!({"iss": ISSUER, "aud": client, "exp": now + 3600, "iat": now,
            "nonce": nonce, "sub": sub, "email": "user@example.com"})
    }
}

#[cfg(test)]
mod tests {
    use super::{testkey::*, *};

    #[test]
    fn accepts_a_valid_token_and_rejects_tampering() {
        let jwks = jwks();
        let good = sign(&claims("oaiapp_1", "n1", "user-1"));
        assert_eq!(
            verify(&good, &jwks, "oaiapp_1", "n1").unwrap(),
            Identity {
                subject: "user-1".into()
            }
        );
        assert_eq!(
            verify(&good, &jwks, "oaiapp_2", "n1"),
            Err(Error::Unauthorized)
        );
        assert_eq!(
            verify(&good, &jwks, "oaiapp_1", "n2"),
            Err(Error::Unauthorized)
        );

        let mut parts: Vec<String> = good.split('.').map(str::to_owned).collect();
        let mut forged = claims("oaiapp_1", "n1", "user-2");
        parts[1] = URL_SAFE_NO_PAD.encode(forged.to_string());
        assert_eq!(
            verify(&parts.join("."), &jwks, "oaiapp_1", "n1"),
            Err(Error::Unauthorized)
        );

        forged["iss"] = "https://evil.example".into();
        assert_eq!(
            verify(&sign(&forged), &jwks, "oaiapp_1", "n1"),
            Err(Error::Unauthorized)
        );
        let mut expired = claims("oaiapp_1", "n1", "user-1");
        expired["exp"] = 1.into();
        assert_eq!(
            verify(&sign(&expired), &jwks, "oaiapp_1", "n1"),
            Err(Error::Unauthorized)
        );
        let mut listed = claims("x", "n1", "user-1");
        listed["aud"] = serde_json::json!(["x", "oaiapp_1"]);
        assert!(verify(&sign(&listed), &jwks, "oaiapp_1", "n1").is_ok());
        assert_eq!(verify("a.b", &jwks, "oaiapp_1", "n1"), Err(Error::Protocol));
    }
}
