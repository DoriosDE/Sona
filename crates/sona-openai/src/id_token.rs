//! Account id from a token payload.
//! The signature is not checked: the token comes straight from the token endpoint.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::Value;

const MAX_TOKEN: usize = 16 * 1024;

/// `chatgpt_account_id`, then the auth claim, then the first organization.
pub(crate) fn account_id(token: &str) -> Option<String> {
    if token.len() > MAX_TOKEN {
        return None;
    }
    let part = token.split('.').nth(1).filter(|p| !p.is_empty())?;
    let bytes = URL_SAFE_NO_PAD.decode(part.trim_end_matches('=')).ok()?;
    let claims: Value = serde_json::from_slice(&bytes).ok()?;
    let text = |v: &Value| v.as_str().map(str::to_owned);
    text(&claims["chatgpt_account_id"])
        .or_else(|| text(&claims["https://api.openai.com/auth"]["chatgpt_account_id"]))
        .or_else(|| text(&claims["organizations"][0]["id"]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn token(claims: Value) -> String {
        format!("h.{}.s", URL_SAFE_NO_PAD.encode(claims.to_string()))
    }

    #[test]
    fn reads_the_account_id_in_order() {
        let all = json!({
            "chatgpt_account_id": "top",
            "https://api.openai.com/auth": {"chatgpt_account_id": "auth"},
            "organizations": [{"id": "org"}],
        });
        assert_eq!(account_id(&token(all)).as_deref(), Some("top"));
        let nested = json!({
            "https://api.openai.com/auth": {"chatgpt_account_id": "auth"},
            "organizations": [{"id": "org"}],
        });
        assert_eq!(account_id(&token(nested)).as_deref(), Some("auth"));
        let org = json!({"organizations": [{"id": "org"}, {"id": "other"}]});
        assert_eq!(account_id(&token(org)).as_deref(), Some("org"));
        assert_eq!(account_id(&token(json!({"sub": "u"}))), None);
        assert_eq!(account_id("opaque"), None);
        assert_eq!(account_id("a..b"), None);
    }
}
