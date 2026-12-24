use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};
use st_captions::model::{self, Archive};
use st_captions::session::EngineKind;
use st_captions::settings::Settings;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn workspace(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("st-model-{name}-{}", std::process::id()));
    fs::create_dir_all(&path).unwrap();
    path
}

/// Serves the archive slowly and records Range headers, like a resumable download server.
async fn serve(bytes: Arc<Vec<u8>>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/model.tar.bz2", listener.local_addr().unwrap());
    let ranges = Arc::new(Mutex::new(Vec::new()));
    let log = ranges.clone();
    tokio::spawn(async move {
        for _ in 0..2 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            loop {
                let mut buffer = [0; 1024];
                let read = socket.read(&mut buffer).await.unwrap();
                request.extend_from_slice(&buffer[..read]);
                if request.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let request = String::from_utf8_lossy(&request).into_owned();
            let range = request.lines().find_map(|line| {
                line.to_ascii_lowercase()
                    .strip_prefix("range: bytes=")
                    .map(str::to_owned)
            });
            let start = range
                .as_deref()
                .and_then(|value| value.trim_end_matches('-').parse::<usize>().ok())
                .unwrap_or(0);
            log.lock().unwrap().push(request);
            if start >= bytes.len() {
                let _ = socket
                    .write_all(b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
                continue;
            }
            let status = if start > 0 {
                "206 Partial Content"
            } else {
                "200 OK"
            };
            let headers = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                bytes.len() - start
            );
            if socket.write_all(headers.as_bytes()).await.is_err() {
                continue;
            }
            for chunk in bytes[start..].chunks(16 * 1024) {
                if socket.write_all(chunk).await.is_err() {
                    break;
                }
                socket.flush().await.unwrap();
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        }
    });
    (url, ranges)
}

#[tokio::test]
async fn an_interrupted_download_resumes_and_is_verified_before_unpacking() {
    let work = workspace("resume");
    let source = work.join("source");
    fs::create_dir(&source).unwrap();
    // Incompressible data makes the server send enough chunks to interrupt it.
    let mut random = 0x1234_5678u32;
    let contents: Vec<u8> = (0..1_200_000)
        .map(|_| {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (random >> 24) as u8
        })
        .collect();
    fs::write(source.join("model.txt"), &contents).unwrap();
    let archive_path = work.join("model.tar.bz2");
    assert!(
        Command::new("/usr/bin/tar")
            .args([
                "-cjf".as_ref(),
                archive_path.as_os_str(),
                "-C".as_ref(),
                source.as_os_str(),
                ".".as_ref()
            ])
            .status()
            .unwrap()
            .success()
    );
    let bytes = Arc::new(fs::read(&archive_path).unwrap());
    let sha256 = Sha256::digest(bytes.as_slice())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let (url, requests) = serve(bytes.clone()).await;
    let archive = Archive {
        url: &url,
        sha256: &sha256,
        size: bytes.len() as u64,
    };
    let target = work.join("installed");
    let cancel = AtomicBool::new(false);

    let error = model::install(&archive, &target, &cancel, |progress| {
        if let model::Progress::Downloading { received, .. } = progress
            && received > 0
        {
            cancel.store(true, Ordering::Relaxed);
        }
    })
    .await
    .unwrap_err();
    assert_eq!(error.to_string(), "已暫停下載");
    assert!(target.with_extension("download").exists());
    assert!(!target.exists());

    cancel.store(false, Ordering::Relaxed);
    model::install(&archive, &target, &cancel, |_| {})
        .await
        .unwrap();
    assert_eq!(fs::read(target.join("model.txt")).unwrap(), contents);
    assert!(!target.with_extension("download").exists());
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(
        requests[1].to_ascii_lowercase().contains("range: bytes="),
        "second request did not resume: {}",
        requests[1]
    );
    fs::remove_dir_all(work).unwrap();
}

#[tokio::test]
async fn a_corrupt_download_is_not_installed() {
    let work = workspace("corrupt");
    let bytes = Arc::new(vec![7; 100_000]);
    let (url, _) = serve(bytes.clone()).await;
    let archive = Archive {
        url: &url,
        sha256: "not-the-right-hash",
        size: bytes.len() as u64,
    };
    let target = work.join("installed");
    let error = model::install(&archive, &target, &AtomicBool::new(false), |_| {})
        .await
        .unwrap_err();
    assert!(error.to_string().contains("損壞"));
    assert!(!target.exists());
    assert!(!target.with_extension("download").exists());
    fs::remove_dir_all(work).unwrap();
}

#[tokio::test]
async fn an_oversized_partial_download_is_discarded_and_restarted() {
    let work = workspace("oversized");
    let source = work.join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("model.txt"), b"ok").unwrap();
    let archive_path = work.join("model.tar.bz2");
    assert!(
        Command::new("/usr/bin/tar")
            .args([
                "-cjf".as_ref(),
                archive_path.as_os_str(),
                "-C".as_ref(),
                source.as_os_str(),
                ".".as_ref()
            ])
            .status()
            .unwrap()
            .success()
    );
    let bytes = Arc::new(fs::read(&archive_path).unwrap());
    let sha256 = Sha256::digest(bytes.as_slice())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let (url, requests) = serve(bytes.clone()).await;
    let archive = Archive {
        url: &url,
        sha256: &sha256,
        size: bytes.len() as u64,
    };
    let target = work.join("installed");
    fs::write(
        target.with_extension("download"),
        vec![9; bytes.len() + 100],
    )
    .unwrap();

    model::install(&archive, &target, &AtomicBool::new(false), |_| {})
        .await
        .unwrap();
    assert_eq!(fs::read(target.join("model.txt")).unwrap(), b"ok");
    let requests = requests.lock().unwrap();
    assert!(
        !requests[0].to_ascii_lowercase().contains("range:"),
        "should restart without a Range header: {}",
        requests[0]
    );
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn the_chosen_model_is_shown_or_else_where_models_are_kept() {
    let data = workspace("shown");
    fs::create_dir_all(&data).unwrap();
    let mut settings = Settings {
        engine: EngineKind::Mlx,
        mlx_model: "owner/name".into(),
        ..Settings::default()
    };
    assert_eq!(model::shown_folder(&settings, &data), (data.clone(), false));
    let chosen = data.join("mlx/owner--name");
    fs::create_dir_all(&chosen).unwrap();
    assert_eq!(model::shown_folder(&settings, &data), (chosen, true));
    settings.mlx_model = "not a link".into();
    let custom = data.join("mlx");
    assert_eq!(model::shown_folder(&settings, &data), (custom, false));
    settings.engine = EngineKind::Qwen;
    assert_eq!(model::shown_folder(&settings, &data), (data.clone(), false));
    let qwen = model::qwen_dir(&data);
    fs::create_dir_all(&qwen).unwrap();
    assert_eq!(model::shown_folder(&settings, &data), (qwen, true));
    fs::remove_dir_all(&data).unwrap();
}

#[test]
fn downloaded_models_are_listed_and_can_be_removed() {
    let data = workspace("listed");
    let mut settings = Settings {
        engine: EngineKind::Mlx,
        ..Settings::default()
    };
    assert!(model::downloaded(&settings, &data).is_empty());
    let custom = data.join("mlx");
    let default = "AFewWordsFromLeo--Qwen3-ASR-1.7B-Cantonese-HK-MLX-8bit";
    for folder in [default, "owner--name", "owner--other.download", "notes"] {
        fs::create_dir_all(custom.join(folder)).unwrap();
        fs::write(custom.join(folder).join("weights"), [0; 7]).unwrap();
    }
    fs::write(custom.join("owner--other.download/version"), "1").unwrap();
    let metal = st_captions::huggingface::metal_library(&custom.join("owner--name"));
    fs::write(metal, "").unwrap();
    fs::create_dir_all(model::qwen_dir(&data).join("tokenizer")).unwrap();
    fs::write(model::qwen_dir(&data).join("tokenizer/vocab"), [0; 5]).unwrap();

    let list = |settings: &Settings| -> Vec<(EngineKind, String, u64, bool)> {
        let models = model::downloaded(settings, &data).into_iter();
        models
            .map(|model| (model.engine, model.link, model.size, model.chosen))
            .collect()
    };
    let link = "https://huggingface.co/owner/name";
    let expected = |chosen: usize| {
        vec![
            (EngineKind::Qwen, String::new(), 5, chosen == 0),
            (EngineKind::Mlx, String::new(), 7, chosen == 1),
            (EngineKind::Mlx, link.into(), 7, chosen == 2),
        ]
    };
    assert_eq!(list(&settings), expected(1), "an empty link is the default");
    settings.mlx_model = "owner/name".into();
    assert_eq!(list(&settings), expected(2));
    settings.engine = EngineKind::Qwen;
    assert_eq!(list(&settings), expected(0));
    settings.engine = EngineKind::Apple;
    assert_eq!(list(&settings), expected(9));

    assert!(model::remove(EngineKind::Mlx, "../qwen3-asr", &data).is_err());
    model::remove(EngineKind::Mlx, link, &data).unwrap();
    model::remove(EngineKind::Qwen, "", &data).unwrap();
    assert_eq!(
        list(&settings),
        [(EngineKind::Mlx, String::new(), 7, false)]
    );
    assert!(custom.join("notes").exists());
    fs::remove_dir_all(&data).unwrap();
}

#[tokio::test]
async fn a_download_that_is_too_large_is_stopped() {
    let work = workspace("endless");
    let (url, _) = serve(Arc::new(vec![7; 1_000_000])).await;
    let archive = Archive {
        url: &url,
        sha256: "",
        size: 50_000,
    };
    let target = work.join("installed");
    let error = model::install(&archive, &target, &AtomicBool::new(false), |_| {})
        .await
        .unwrap_err();
    assert!(error.to_string().contains("比預期大"), "{error:#}");
    assert!(!target.exists());
    assert!(!target.with_extension("download").exists());
    fs::remove_dir_all(work).unwrap();
}
