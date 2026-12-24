use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde_json::json;
use sha2::{Digest, Sha256};
use st_captions::huggingface::{self, Repo};
use st_captions::model::{Archive, Progress};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Serves these files by path, like Hugging Face, and records what was asked for.
async fn serve(files: HashMap<String, Vec<u8>>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let site = format!("http://{}", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = requests.clone();
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = vec![0; 8192];
            let read = socket.read(&mut request).await.unwrap();
            let request = String::from_utf8_lossy(&request[..read]).into_owned();
            let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
            let (status, body) = match files.get(&path) {
                Some(body) => ("200 OK", body.as_slice()),
                None => ("401 Unauthorized", &b""[..]),
            };
            log.lock().unwrap().push(path);
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = socket.write_all(head.as_bytes()).await;
            let _ = socket.write_all(body).await;
        }
    });
    (site, requests)
}

struct Fixture {
    data: PathBuf,
    site: String,
    metal: Vec<u8>,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Fixture {
    async fn new(name: &str, config: &str, weights: &[u8], claimed: &str) -> Self {
        let data = std::env::temp_dir().join(format!("st-hf-{name}-{}", std::process::id()));
        let library = data.join("source/mlx/lib");
        fs::create_dir_all(&library).unwrap();
        fs::write(library.join("mlx.metallib"), b"metal").unwrap();
        let zip = data.join("metal.zip");
        let status = Command::new("/usr/bin/tar")
            .args(["--format", "zip", "-cf"])
            .arg(&zip)
            .arg("-C")
            .arg(data.join("source"))
            .arg("mlx")
            .status()
            .unwrap();
        assert!(status.success());
        let metal = fs::read(zip).unwrap();

        let small = |name: &str, body: &str| json!({ "rfilename": name, "size": body.len() });
        let listing = json!({
            "sha": "abc",
            "siblings": [
                { "rfilename": "model.safetensors", "size": weights.len(), "lfs": { "sha256": claimed } },
                small("config.json", config),
                small("vocab.json", "{}"),
                small("tokenizer_config.json", "{}"),
                { "rfilename": "../escape.safetensors", "size": 1, "lfs": { "sha256": "" } },
                { "rfilename": "extra/large.safetensors", "size": 1, "lfs": { "sha256": "" } },
                small("setup.py", "x"),
            ],
        });
        let file = |name: &str| format!("/owner/model/resolve/abc/{name}");
        let (site, requests) = serve(HashMap::from([
            (
                "/api/models/owner/model?blobs=true".into(),
                listing.to_string().into_bytes(),
            ),
            (file("config.json"), config.into()),
            (file("vocab.json"), b"{}".into()),
            (file("tokenizer_config.json"), b"{}".into()),
            (file("model.safetensors"), weights.into()),
            ("/metal.whl".into(), metal.clone()),
        ]))
        .await;
        Self {
            data,
            site,
            metal,
            requests,
        }
    }

    async fn install(&self, link: &str) -> (anyhow::Result<()>, Vec<Progress>) {
        let mut progress = Vec::new();
        let result = huggingface::install(
            &self.site,
            &Archive {
                url: &format!("{}/metal.whl", self.site),
                sha256: &hash(&self.metal),
                size: self.metal.len() as u64,
            },
            &Repo::parse(link).unwrap(),
            &self.data,
            &AtomicBool::new(false),
            |step| progress.push(step),
        )
        .await;
        (result, progress)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.data);
    }
}

const CONFIG: &str = r#"{"model_type":"qwen3_asr","thinker_config":{"audio_config":{}},"quantization":{"group_size":64,"bits":8,"mode":"affine"}}"#;

#[tokio::test]
async fn a_linked_model_is_installed_and_can_be_removed() {
    let fixture = Fixture::new("install", CONFIG, b"weights", &hash(b"weights")).await;
    let repo = Repo::parse("owner/model").unwrap();
    let folder = repo.folder(&fixture.data);
    assert!(!huggingface::installed(&folder));

    let (result, progress) = fixture.install("owner/model").await;
    result.unwrap();
    assert!(huggingface::installed(&folder));
    let mut files: Vec<_> = fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    assert_eq!(
        files,
        [
            "config.json",
            "model.safetensors",
            "tokenizer_config.json",
            "vocab.json"
        ]
    );
    assert_eq!(
        fs::read(huggingface::metal_library(&folder)).unwrap(),
        b"metal"
    );
    let last = progress.iter().rev().find_map(|step| match step {
        Progress::Downloading { received, total } => Some((*received, *total)),
        _ => None,
    });
    let (received, total) = last.unwrap();
    assert_eq!(received, total);

    huggingface::remove(&repo, &fixture.data).unwrap();
    assert!(!folder.exists());
}

#[tokio::test]
async fn other_kinds_of_models_are_refused_before_their_weights_are_downloaded() {
    let config = r#"{"model_type":"whisper"}"#;
    let fixture = Fixture::new("kind", config, b"weights", &hash(b"weights")).await;
    let error = fixture.install("owner/model").await.0.unwrap_err();
    assert!(error.to_string().contains("不支援這個模型"), "{error}");
    let requests = fixture.requests.lock().unwrap();
    assert!(!requests.iter().any(|path| path.ends_with(".safetensors")));
}

#[tokio::test]
async fn damaged_weights_are_not_installed() {
    let fixture = Fixture::new("damaged", CONFIG, b"weights", &hash(b"other")).await;
    let error = fixture.install("owner/model").await.0.unwrap_err();
    assert!(error.to_string().contains("損壞"), "{error}");
    let folder = Repo::parse("owner/model").unwrap().folder(&fixture.data);
    assert!(!folder.exists());
}

#[tokio::test]
async fn a_missing_model_is_explained() {
    let fixture = Fixture::new("missing", CONFIG, b"weights", "").await;
    let error = fixture.install("owner/none").await.0.unwrap_err();
    assert!(error.to_string().contains("找不到這個模型"), "{error}");
}
