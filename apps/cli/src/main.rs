//! Portable smoke test and PCM pipe. stdout carries the final text only.
#![forbid(unsafe_code)]
mod anthropic;
mod correct;
mod openai;
mod token_helper;
use sona_anthropic::AnthropicStt;
use sona_core::{Error, Phase, Result, Session, Transcriber, FRAME_SAMPLES};
use sona_mock::MockStt;
use std::{
    io::{self, Read},
    sync::Arc,
    time::Duration,
};
use tokio::sync::mpsc;

const HELP: &str = "sona-cli demo | mock [lang] | anthropic [lang] [--token-helper ABSOLUTE_PATH | --oauth-dir ABSOLUTE_DIR]
sona-cli vosk [lang] [--model MODEL_DIR]
Use an unpacked model (--model or SONA_VOSK_MODEL). Set SONA_VOSK_LIBRARY to an absolute library path or place the native library beside sona-cli.
sona-cli (login | status | migrate | logout) --oauth-dir ABSOLUTE_DIR
sona-cli auth-check (--token-helper ABSOLUTE_PATH | --oauth-dir ABSOLUTE_DIR)
sona-cli correct [lang] --model (claude-haiku-4-5-20251001 | scripted) [--token-helper ABSOLUTE_PATH | --oauth-dir ABSOLUTE_DIR]
Input: raw s16le mono 16 kHz via stdin. EOF finalizes. Ctrl+C cancels.
correct reads UTF-8 text via stdin and sends only that text to Claude. scripted runs offline.
sona-cli openai --help shows the OpenAI commands (ChatGPT plan, text correction, experimental transcription).
demo uses synthetic silence and the mock provider. No network.
anthropic sends audio to an unofficial remote service and requires SONA_VOICE_TOKEN, OAuth or a trusted helper.
Use only when authorized. Never pass secrets as arguments.";

fn main() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("Tokio");
    if let Err(e) = rt.block_on(run()) {
        eprintln!("Sona: {e}");
        std::process::exit(1)
    }
}

async fn run() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap_or_else(|| "demo".to_owned());
    if mode == "correct" {
        return correct::correct(args).await;
    }
    if mode == "openai" {
        return openai::run(args).await;
    }
    let mut args = args.peekable();
    let language = if matches!(mode.as_str(), "mock" | "anthropic" | "vosk")
        && args.peek().is_some_and(|s| !s.starts_with('-'))
    {
        args.next().unwrap()
    } else {
        "de".to_string()
    };
    let source = args.next();
    let path = args.next().map(std::path::PathBuf::from);
    if mode == "vosk" {
        if args.next().is_some() {
            return Err(Error::Protocol);
        }
        let model = match (source.as_deref(), path) {
            (Some("--model"), Some(dir)) => dir,
            (None, None) => std::env::var_os("SONA_VOSK_MODEL")
                .map(std::path::PathBuf::from)
                .ok_or_else(|| {
                    eprintln!("Specify --model MODEL_DIR or set SONA_VOSK_MODEL.");
                    Error::Protocol
                })?,
            _ => return Err(Error::Protocol),
        };
        let vosk = sona_vosk::ModelSpec::new(model, &language)
            .and_then(sona_vosk::VoskStt::load)
            .map_err(|err| {
                eprintln!("Vosk: {err}");
                Error::LocalModel
            })?;
        return dictate(&mode, &language, Arc::new(vosk)).await;
    }
    if matches!(mode.as_str(), "login" | "status" | "migrate" | "logout") {
        return match (source.as_deref(), path, args.next()) {
            (Some("--oauth-dir"), Some(dir), None) => anthropic::manage(&mode, dir).await,
            _ => Err(Error::Protocol),
        };
    }
    if args.next().is_some()
        || (source.is_some() && !matches!(mode.as_str(), "anthropic" | "auth-check"))
    {
        return Err(Error::Protocol);
    }
    let voice = || {
        match (source.as_deref(), path) {
            (None, None) if mode == "anthropic" => token_helper::client(None),
            (Some("--token-helper"), Some(path)) => token_helper::client(Some(path)),
            (Some("--oauth-dir"), Some(dir)) => sona_credentials::anthropic::client(dir),
            _ => Err(Error::Protocol),
        }
        .map(|client| AnthropicStt::with_client(Arc::new(client)))
    };
    if mode == "auth-check" {
        voice()?.prepare().await?;
        println!("Token ready. Voice access not tested.");
        return Ok(());
    }
    let provider: Arc<dyn Transcriber> = match mode.as_str() {
        "demo" | "mock" => Arc::new(MockStt::default()),
        "anthropic" => Arc::new(voice()?),
        "--help" | "-h" => {
            println!("{HELP}\n\n{}", openai::HELP);
            return Ok(());
        }
        _ => {
            eprintln!("{HELP}");
            return Err(Error::Protocol);
        }
    };
    dictate(&mode, &language, provider).await
}

async fn dictate(mode: &str, language: &str, provider: Arc<dyn Transcriber>) -> Result<()> {
    eprintln!("Sona · {}", provider.id());
    let session = Session::start(provider, language)?;
    let mut updates = session.updates();
    let (tx, mut rx) = mpsc::channel(10);
    if mode == "demo" {
        tokio::spawn(async move {
            for _ in 0..4 {
                if tx.send(Ok(vec![0; FRAME_SAMPLES])).await.is_err() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
        });
    } else {
        // Blocking OS reads must not delay cancellation or runtime shutdown.
        std::thread::spawn(move || {
            if let Err(e) = read_pcm(io::stdin().lock(), &tx) {
                let _ = tx.blocking_send(Err(e));
            }
        });
    }
    tokio::select! {
        result=async move {
            loop {
                tokio::select!{
                    update=updates.next()=>match update {
                        Some(s)=>match s.phase {
                            Phase::Failed(e)=>return Err(e),
                            Phase::Listening=>eprintln!("> {} {}",s.committed,s.pending),
                            _=>{}
                        }
                        None=>return Err(Error::Worker)
                    },
                    block=rx.recv()=>match block{
                        Some(b)=>session.push(&b?).await?,
                        None=>break,
                    }
                }
            }
            session.finish().await
        }=>{println!("{}",result?);Ok(())}
        _=tokio::signal::ctrl_c()=>Err(Error::Cancelled)
    }
}

fn read_pcm(mut input: impl Read, tx: &mpsc::Sender<Result<Vec<i16>>>) -> Result<()> {
    let mut frame = [0u8; FRAME_SAMPLES * 2];
    loop {
        let mut used = 0;
        while used < frame.len() {
            match input.read(&mut frame[used..]) {
                Ok(0) => break,
                Ok(n) => used += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(Error::Transport),
            }
        }
        if used == 0 {
            return Ok(());
        }
        if used % 2 != 0 {
            return Err(Error::InvalidFrame);
        }
        let (pairs, _) = frame[..used].as_chunks::<2>();
        let samples = pairs.iter().map(|p| i16::from_le_bytes(*p)).collect();
        if tx.blocking_send(Ok(samples)).is_err() {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_tail_and_endianness() {
        let (tx, mut rx) = mpsc::channel(3);
        let mut data = vec![0; 640];
        data.extend([255, 255, 1, 2]);
        read_pcm(&data[..], &tx).unwrap();
        assert_eq!(rx.try_recv().unwrap().unwrap().len(), 320);
        assert_eq!(rx.try_recv().unwrap().unwrap(), [-1, 513]);
        assert_eq!(read_pcm(&[42][..], &tx), Err(Error::InvalidFrame));
    }
}
