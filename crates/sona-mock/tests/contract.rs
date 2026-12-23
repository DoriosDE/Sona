use sona_core::{async_trait, Error, Phase, Result, Session, Stream, Transcriber};
use sona_mock::MockStt;
use std::sync::Arc;
struct Count;
#[async_trait]
impl Transcriber for Count {
    fn id(&self) -> &'static str {
        "count"
    }
    async fn run(&self, io: &mut Stream) -> Result<()> {
        io.ready();
        let mut count = 0;
        while let Some(data) = io.recv().await {
            count += data.len()
        }
        io.partial(&format!("{} {count}", io.language()));
        io.commit();
        Ok(())
    }
}
#[tokio::test]
async fn same_pipeline_two_runtime_providers() {
    async fn dictate(p: Arc<dyn Transcriber>) -> String {
        let s = Session::start(p, "DE_de").unwrap();
        let ui = s.updates();
        s.push(&[42; 320]).await.unwrap();
        s.try_push(&[-1; 17]).unwrap();
        let result = s.finish().await.unwrap();
        assert_eq!(ui.latest().phase, Phase::Done);
        result
    }
    assert_eq!(dictate(Arc::new(Count)).await, "de 337");
    assert_eq!(
        dictate(Arc::new(MockStt::default())).await,
        "Hallo von Sona."
    );
}
#[tokio::test]
async fn rejects_invalid_and_empty_frames() {
    let p = Arc::new(MockStt::default());
    assert!(matches!(
        Session::start(p.clone(), "???"),
        Err(Error::Language)
    ));
    let s = Session::start(p, "de").unwrap();
    assert_eq!(s.push(&[]).await, Err(Error::InvalidFrame));
    assert_eq!(s.try_push(&[0; 321]), Err(Error::InvalidFrame));
    assert_eq!(s.finish().await, Err(Error::EmptyAudio));
}
#[tokio::test]
async fn bounded_backpressure() {
    let s = Session::start(Arc::new(Count), "en").unwrap();
    for _ in 0..750 {
        s.try_push(&[1]).unwrap();
    }
    assert_eq!(s.try_push(&[1]), Err(Error::Busy));
    s.push(&[1]).await.unwrap();
    assert_eq!(s.finish().await.unwrap(), "en 751");
}
#[tokio::test]
async fn partial_then_cancel_or_drop() {
    for cancel in [true, false] {
        let s = Session::start(Arc::new(MockStt::default()), "de").unwrap();
        let mut ui = s.updates();
        s.push(&[1]).await.unwrap();
        while ui.next().await.unwrap().pending.is_empty() {}
        assert_eq!(ui.latest().pending, "Hallo");
        if cancel {
            s.cancel().await
        } else {
            drop(s)
        }
        assert_eq!(ui.latest().phase, Phase::Cancelled);
        assert!(ui.latest().pending.is_empty());
    }
}
