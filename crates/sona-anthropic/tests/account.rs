use sona_anthropic::{AccessToken, AnthropicClient};
use sona_core::AuthStatus;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[tokio::test]
async fn account_access_is_lazy_and_independent_of_voice() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let client = Arc::new(AnthropicClient::with_on_demand_source(Arc::new(
        move || {
            count.fetch_add(1, Ordering::SeqCst);
            async { AccessToken::new("synthetic", None) }
        },
    )));
    assert_eq!(client.capabilities().stt.is_some(), cfg!(feature = "stt"));
    assert_eq!(
        client.capabilities().correction.is_some(),
        cfg!(feature = "correction")
    );
    assert_eq!(*client.auth_status().borrow(), AuthStatus::Idle);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    client.prepare().await.unwrap();
    #[cfg(feature = "stt")]
    {
        use sona_anthropic::AnthropicStt;
        let stt = AnthropicStt::with_client(client.clone());
        stt.prepare().await.unwrap();
        assert_eq!(*stt.auth_status().borrow(), AuthStatus::Ready);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
