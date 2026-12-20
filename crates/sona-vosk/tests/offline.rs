//! Optional native contract test with an explicitly provided model.
use sona_core::{Error, Session, FRAME_SAMPLES};
use sona_vosk::{ModelSpec, Vosk};
use std::sync::Arc;

#[tokio::test]
#[ignore = "requires SONA_VOSK_MODEL, SONA_VOSK_LIBRARY and a German SONA_TEST_PCM file"]
async fn reuse_model_across_sessions() {
    let spec = ModelSpec::new(std::env::var_os("SONA_VOSK_MODEL").unwrap(), "de-DE").unwrap();
    let provider = Arc::new(Vosk::load(spec).unwrap());
    assert_eq!(provider.model().language(), "de");
    let wrong = Session::start(provider.clone(), "en").unwrap();
    assert_eq!(wrong.finish().await, Err(Error::Language));
    let cancelled = Session::start(provider.clone(), "de").unwrap();
    cancelled.push(&[0; FRAME_SAMPLES]).await.unwrap();
    cancelled.cancel().await;
    let audio = std::fs::read(std::env::var_os("SONA_TEST_PCM").unwrap()).unwrap();
    assert_eq!(audio.len() % 2, 0);
    let pcm: Vec<_> = audio
        .chunks_exact(2)
        .map(|p| i16::from_le_bytes([p[0], p[1]]))
        .collect();
    let session = Session::start(provider.clone(), "de").unwrap();
    for frame in pcm.chunks(FRAME_SAMPLES) {
        session.push(frame).await.unwrap();
    }
    assert!(!session.finish().await.unwrap().is_empty());
    let silent = Session::start(provider, "de").unwrap();
    silent.push(&[0; FRAME_SAMPLES]).await.unwrap();
    assert_eq!(silent.finish().await, Err(Error::NoSpeech));
}
