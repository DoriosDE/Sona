//! Contract of `Correction`, checked with the scripted corrector.
use sona_core::{
    async_trait, Correction, Error, Outcome, Result, Session, Stream, Transcriber,
    CORRECTION_TIMEOUT,
};
use sona_mock::ScriptedCorrector;
use std::{
    sync::{atomic::Ordering, Arc},
    time::Duration,
};

const RAW: &str = "wir treffen uns äh am dienstag nein am mittwoch um 14 uhr";
const FIXED: &str = "Wir treffen uns am Mittwoch um 14 Uhr.";

fn scripted() -> ScriptedCorrector {
    ScriptedCorrector::new().reply(RAW, FIXED)
}

struct Words(&'static str);
#[async_trait]
impl Transcriber for Words {
    fn id(&self) -> &'static str {
        "words"
    }
    async fn run(&self, io: &mut Stream) -> Result<()> {
        io.ready();
        while io.recv().await.is_some() {}
        io.partial(self.0);
        io.commit();
        Ok(())
    }
}

async fn dictate() -> String {
    let s = Session::start(Arc::new(Words(RAW)), "de").unwrap();
    s.push(&[0; 320]).await.unwrap();
    s.finish().await.unwrap()
}

#[tokio::test]
async fn mock_transcript_then_correction() {
    let original = dictate().await;
    let c = Correction::start(Some(Arc::new(scripted())), original, "de");
    assert_eq!(c.original(), RAW);
    let outcome = c.finish().await;
    assert_eq!(outcome.text(), FIXED);
    assert_eq!(outcome.original(), RAW);
}

#[tokio::test]
async fn off_never_calls_the_corrector() {
    let corrector = scripted();
    let calls = corrector.calls();
    let off = Correction::start(None, RAW.into(), "de");
    assert!(!off.is_active());
    assert_eq!(
        off.finish().await,
        Outcome::Off {
            original: RAW.into()
        }
    );
    let blank = Correction::start(Some(Arc::new(corrector)), "  ".into(), "de");
    assert!(matches!(blank.finish().await, Outcome::Off { .. }));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[tokio::test(start_paused = true)]
async fn deadline_keeps_the_original() {
    let slow = scripted().delay(CORRECTION_TIMEOUT + Duration::from_millis(1));
    let c = Correction::start(Some(Arc::new(slow)), RAW.into(), "de");
    let outcome = c.finish().await;
    assert_eq!(
        outcome,
        Outcome::Unavailable {
            original: RAW.into(),
            error: Error::Timeout
        }
    );
    assert_eq!(outcome.text(), RAW);
}

#[tokio::test(start_paused = true)]
async fn answer_just_before_deadline_is_used() {
    let slow = scripted().delay(CORRECTION_TIMEOUT - Duration::from_millis(1));
    let c = Correction::start(Some(Arc::new(slow)), RAW.into(), "de");
    assert_eq!(c.finish().await.text(), FIXED);
}

#[tokio::test]
async fn errors_and_empty_answers_keep_the_original() {
    for (corrector, error) in [
        (scripted().fail(Error::Transport), Error::Transport),
        (scripted().fail(Error::Rejected(429)), Error::Rejected(429)),
        (ScriptedCorrector::new().reply(RAW, " "), Error::Protocol),
    ] {
        let c = Correction::start(Some(Arc::new(corrector)), RAW.into(), "de");
        let outcome = c.finish().await;
        assert_eq!(outcome.text(), RAW);
        assert_eq!(
            outcome,
            Outcome::Unavailable {
                original: RAW.into(),
                error
            }
        );
    }
}

#[tokio::test(start_paused = true)]
async fn keep_original_and_cancel_discard_late_answers() {
    let corrector = Arc::new(scripted().delay(Duration::from_secs(2)));
    let c = Correction::start(Some(corrector.clone()), RAW.into(), "de");
    tokio::task::yield_now().await;
    assert_eq!(c.keep_original(), RAW);
    let c = Correction::start(Some(corrector.clone()), RAW.into(), "de");
    tokio::task::yield_now().await;
    c.cancel();
    tokio::time::advance(Duration::from_secs(3)).await;
    assert_eq!(corrector.calls().load(Ordering::SeqCst), 2);
    // Only the dropped handles held the tasks; nothing else holds the corrector.
    tokio::task::yield_now().await;
    assert_eq!(Arc::strong_count(&corrector), 1);
}
