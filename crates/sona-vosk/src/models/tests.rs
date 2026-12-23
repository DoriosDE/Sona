use super::*;
use std::io::Read;
use std::net::TcpListener;
use std::sync::Mutex;
use zip::write::{SimpleFileOptions, ZipWriter};

const NAME: &str = "vosk-model-test";
const FILES: [&str; 2] = [
    "vosk-model-test/am/final.mdl",
    "vosk-model-test/conf/model.conf",
];

fn archive(files: &[&str]) -> Vec<u8> {
    let mut zip = ZipWriter::new(io::Cursor::new(Vec::new()));
    for name in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(&[7; 5000]).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// A catalog entry that matches the archive.
fn entry(archive: &[u8]) -> &'static mut Model {
    let hash = digest::digest(&digest::SHA256, archive);
    let hash: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    Box::leak(Box::new(model(
        NAME,
        "de",
        archive.len() as u64,
        hash.leak(),
    )))
}

/// Answers one request. `promised` is the length in the header. Keeps the connection open for as
/// long as the client does.
fn serve(status: &str, promised: usize, body: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let head = format!("HTTP/1.1 {status}\r\nContent-Length: {promised}\r\n\r\n");
    std::thread::spawn(move || {
        let (mut client, _) = listener.accept().unwrap();
        let mut request = [0; 4096];
        let _ = client.read(&mut request);
        let _ = client.write_all(head.as_bytes());
        let _ = client.write_all(&body);
        let _ = client.read(&mut request);
    });
    address
}

fn models(source: String) -> (Models, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let mut models = Models::new(dir.path().join("models"));
    models.source = source;
    (models, dir)
}

fn left(models: &Models) -> Vec<String> {
    fs::read_dir(&models.directory)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect()
}

#[test]
fn the_catalog_is_consistent() {
    let (models, _dir) = models(String::new());
    for model in &MODELS {
        assert_eq!(Model::find(model.name), Some(model));
        assert_eq!(model.sha256.len(), 64, "{}", model.name);
        for file in ["am/final.mdl", "conf/model.conf"] {
            let file = models.directory.join(model.name).join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "").unwrap();
        }
        // A dictation starts only if both agree.
        assert_eq!(models.spec(model).unwrap().language(), model.code());
        assert_eq!(MODELS.iter().filter(|m| m.name == model.name).count(), 1);
    }
    assert_eq!(Model::find("../settings"), None);
}

#[tokio::test]
async fn downloads_replaces_and_deletes_a_model() {
    let zip = archive(&FILES);
    let model = entry(&zip);
    let (mut models, _dir) = models(serve("200 OK", zip.len(), zip.clone()));
    assert!(models.spec(model).is_err());
    let seen = Mutex::new(Vec::new());
    let progress = |percent| seen.lock().unwrap().push(percent);
    models.download(model, progress).await.unwrap();
    assert_eq!(seen.lock().unwrap().last(), Some(&100));
    assert_eq!(models.spec(model).unwrap().language(), "de");
    assert_eq!(left(&models), [NAME]);

    models.source = serve("200 OK", zip.len(), zip);
    models.download(model, |_| ()).await.unwrap();
    assert_eq!(left(&models), [NAME]);

    models.delete(model).unwrap();
    models.delete(model).unwrap();
    assert!(models.spec(model).is_err());
    assert!(left(&models).is_empty());
}

#[tokio::test]
async fn refuses_what_is_not_the_expected_model() {
    let good = archive(&FILES);
    let mut changed = good.clone();
    changed[60] ^= 1;
    let mut longer = good.clone();
    longer.push(0);
    let outside = archive(&[FILES[0], FILES[1], "../../outside.txt"]);
    let incomplete = archive(&FILES[..1]);
    for (name, body, model) in [
        ("changed", changed, entry(&good)),
        ("longer", longer, entry(&good)),
        ("outside", outside.clone(), entry(&outside)),
        ("incomplete", incomplete.clone(), entry(&incomplete)),
        ("no zip", b"text".to_vec(), entry(b"text")),
    ] {
        let (models, dir) = models(serve("200 OK", body.len(), body));
        let result = models.download(model, |_| ()).await;
        assert!(
            matches!(result, Err(DownloadError::Damaged)),
            "{name}: {result:?}"
        );
        assert!(left(&models).is_empty(), "{name}");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1, "{name}");
    }
}

#[tokio::test]
async fn a_server_error_leaves_nothing_behind() {
    let zip = archive(&FILES);
    let (models, _dir) = models(serve("404 Not Found", 0, Vec::new()));
    let result = models.download(entry(&zip), |_| ()).await;
    assert!(matches!(result, Err(DownloadError::Network(_))));
    assert!(left(&models).is_empty());
}

#[tokio::test]
async fn cancelling_keeps_the_old_model() {
    let zip = archive(&FILES);
    let model = entry(&zip);
    let (mut models, _dir) = models(serve("200 OK", zip.len(), zip.clone()));
    models.download(model, |_| ()).await.unwrap();
    // Sends half and then stalls.
    models.source = serve("200 OK", zip.len(), zip[..zip.len() / 2].to_vec());
    let started = tokio::sync::Notify::new();
    tokio::select! {
        result = models.download(model, |_| started.notify_one()) => panic!("{result:?}"),
        () = started.notified() => {}
    }
    assert_eq!(left(&models), [NAME]);
    assert!(models.spec(model).is_ok());
}

#[test]
fn starting_removes_only_unfinished_downloads() {
    let dir = tempfile::tempdir().unwrap();
    for name in [".unfinished-abc", NAME] {
        fs::create_dir_all(dir.path().join(name).join("am")).unwrap();
    }
    assert_eq!(left(&Models::new(dir.path().to_owned())), [NAME]);
}
