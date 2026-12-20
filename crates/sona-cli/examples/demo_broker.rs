//! Offline fixture for auth-check only. Never returns real credentials.
use std::time::{SystemTime, UNIX_EPOCH};
fn main() {
    let expires_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 3600;
    println!(
        "{}",
        serde_json::json!({"access_token":"offline-fixture-only","expires_at":expires_at})
    );
}
