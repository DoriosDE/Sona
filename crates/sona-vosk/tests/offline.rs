//! Optional native contract test with an explicitly provided model.
use sona_core::{Error, Session, FRAME_SAMPLES};
use sona_vosk::{ModelSpec, VoskStt};
use std::sync::Arc;

#[tokio::test]
#[ignore = "requires SONA_TEST_MODEL, SONA_VOSK_LIBRARY and a German SONA_TEST_PCM file"]
async fn reuse_model_across_sessions() {
    let spec = ModelSpec::new(std::env::var_os("SONA_TEST_MODEL").unwrap(), "de-DE").unwrap();
    let provider = Arc::new(VoskStt::load(spec).unwrap());
    assert_eq!(provider.model().language(), "de");
    let wrong = Session::start(provider.clone(), "en").unwrap();
    assert_eq!(wrong.finish().await, Err(Error::Language));
    let cancelled = Session::start(provider.clone(), "de").unwrap();
    cancelled.push(&[0; FRAME_SAMPLES]).await.unwrap();
    cancelled.cancel().await;
    let audio = std::fs::read(std::env::var_os("SONA_TEST_PCM").unwrap()).unwrap();
    assert_eq!(audio.len() % 2, 0);
    let (pairs, _) = audio.as_chunks::<2>();
    let pcm: Vec<_> = pairs.iter().map(|p| i16::from_le_bytes(*p)).collect();
    let session = Session::start(provider.clone(), "de").unwrap();
    for frame in pcm.chunks(FRAME_SAMPLES) {
        session.push(frame).await.unwrap();
    }
    assert!(!session.finish().await.unwrap().is_empty());
    let silent = Session::start(provider, "de").unwrap();
    silent.push(&[0; FRAME_SAMPLES]).await.unwrap();
    assert_eq!(silent.finish().await, Err(Error::NoSpeech));
}
