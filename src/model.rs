use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use reqwest::{StatusCode, header::RANGE};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::huggingface::{self, Repo};
use crate::language::t;
use crate::session::EngineKind;
use crate::settings::Settings;

/// Silero voice activity detector (MIT licence), small enough to ship inside the app.
const VOICE_DETECTOR: &[u8] = include_bytes!("../assets/silero_vad.onnx");

pub struct Archive<'a> {
    pub url: &'a str,
    pub sha256: &'a str,
    pub size: u64,
}

pub const QWEN: Archive<'static> = Archive {
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25.tar.bz2",
    sha256: "393f8a14e2f5fb96746aaab342997a40641001fbd5bf9592a080a8329178ee96",
    size: 878_702_423,
};

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "phase", rename_all = "lowercase")]
pub enum Progress {
    Downloading { received: u64, total: u64 },
    Verifying,
    Extracting,
}

/// File name of the voice detector in the data folder.
pub const VOICE_DETECTOR_FILE: &str = "silero_vad.onnx";

/// The voice detector can only be loaded from a file.
pub fn write_voice_detector(data: &Path) -> Result<()> {
    let path = data.join(VOICE_DETECTOR_FILE);
    if fs::read(&path).ok().as_deref() != Some(VOICE_DETECTOR) {
        fs::write(&path, VOICE_DETECTOR)?;
    }
    Ok(())
}

pub fn qwen_dir(data: &Path) -> PathBuf {
    data.join("qwen3-asr")
}

/// Where the model of the chosen engine is, or would be.
pub fn folder(settings: &Settings, data: &Path) -> Result<PathBuf> {
    folder_of(settings.engine, &settings.mlx_model, data)
}

/// A model on this Mac that the user can switch to.
#[derive(Debug, PartialEq, Serialize)]
pub struct Downloaded {
    pub engine: EngineKind,
    /// `Settings::mlx_model` for it, if it is one from Hugging Face.
    pub link: String,
    pub name: String,
    /// In bytes.
    pub size: u64,
    pub chosen: bool,
}

pub fn downloaded(settings: &Settings, data: &Path) -> Vec<Downloaded> {
    let chosen = folder(settings, data).ok();
    let mut found = Vec::new();
    let mut add = |engine, link, name: String, folder: PathBuf| {
        found.push(Downloaded {
            engine,
            link,
            name,
            size: size(&folder),
            chosen: engine == settings.engine && chosen.as_ref() == Some(&folder),
        });
    };
    let qwen = qwen_dir(data);
    if installed(EngineKind::Qwen, &qwen) {
        let name = "Qwen3-ASR-0.6B (CPU)".into();
        add(EngineKind::Qwen, String::new(), name, qwen);
    }
    for repo in huggingface::downloaded(data) {
        add(
            EngineKind::Mlx,
            repo.link(),
            repo.title(),
            repo.folder(data),
        );
    }
    found
}

fn size(folder: &Path) -> u64 {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .map(|entry| match entry.metadata() {
            Ok(entry_data) if entry_data.is_dir() => size(&entry.path()),
            Ok(entry_data) => entry_data.len(),
            Err(_) => 0,
        })
        .sum()
}

/// The folder of one of the models that `downloaded` lists.
pub fn folder_of(engine: EngineKind, link: &str, data: &Path) -> Result<PathBuf> {
    match engine {
        EngineKind::Mlx => Ok(Repo::parse(link)?.folder(data)),
        _ => Ok(qwen_dir(data)),
    }
}

/// Deletes one of the models that `downloaded` lists.
pub fn remove(engine: EngineKind, link: &str, data: &Path) -> Result<()> {
    match engine {
        EngineKind::Apple => Ok(()),
        EngineKind::Qwen => Ok(fs::remove_dir_all(qwen_dir(data))?),
        EngineKind::Mlx => huggingface::remove(&Repo::parse(link)?, data),
    }
}

/// What to open for the user to see the chosen model, and whether to select it in the folder it is in
/// rather than show its contents.
pub fn shown_folder(settings: &Settings, data: &Path) -> (PathBuf, bool) {
    if let Ok(model) = folder(settings, data)
        && model.is_dir()
    {
        return (model, true);
    }
    let custom = data.join("mlx");
    if settings.engine == EngineKind::Mlx && custom.is_dir() {
        return (custom, false);
    }
    (data.to_owned(), false)
}

/// Model folders only appear once a verified download is complete.
pub fn installed(engine: EngineKind, folder: &Path) -> bool {
    match engine {
        EngineKind::Apple => true,
        EngineKind::Qwen => folder.is_dir(),
        EngineKind::Mlx => huggingface::installed(folder),
    }
}

/// Downloads and unpacks the archive to `target`, continuing an interrupted download.
pub async fn install(
    archive: &Archive<'_>,
    target: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(Progress),
) -> Result<()> {
    let download = target.with_extension("download");
    let total = archive.size;
    fetch(archive, &download, cancel, &mut |received| {
        progress(Progress::Downloading { received, total })
    })
    .await?;

    progress(Progress::Verifying);
    if sha256(&download)? != archive.sha256 {
        fs::remove_file(&download)?;
        bail!(t(
            "下載的模型檔案損壞，請重新下載",
            "The downloaded model is damaged. Please download it again."
        ));
    }

    progress(Progress::Extracting);
    let unpacked = target.with_extension("unpacked");
    unpack(
        &download,
        &unpacked,
        &["--strip-components", "1", "--exclude", "*/test_wavs"],
    )
    .await?;
    fs::rename(&unpacked, target)?;
    fs::remove_file(&download)?;
    Ok(())
}

/// Unpacks an archive into a new folder; `options` go to `tar`.
pub(crate) async fn unpack(archive: &Path, folder: &Path, options: &[&str]) -> Result<()> {
    if folder.exists() {
        fs::remove_dir_all(folder)?;
    }
    fs::create_dir_all(folder)?;
    let tar = tokio::process::Command::new("/usr/bin/tar")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(folder)
        .args(options)
        .output()
        .await?;
    ensure!(
        tar.status.success(),
        "{}{}",
        t("無法解壓模型：", "Could not unpack the model: "),
        String::from_utf8_lossy(&tar.stderr).trim()
    );
    Ok(())
}

/// Downloads a file, continuing where an earlier attempt stopped.
pub(crate) async fn fetch(
    archive: &Archive<'_>,
    path: &Path,
    cancel: &AtomicBool,
    progress: &mut impl FnMut(u64),
) -> Result<()> {
    let total = archive.size;
    let mut received = fs::metadata(path).map_or(0, |file| file.len());
    if received > total {
        // A corrupt partial file is longer than the real archive; start over.
        fs::remove_file(path)?;
        received = 0;
    }
    if received == total {
        return Ok(());
    }
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .build()?;
    let mut request = client.get(archive.url);
    if received > 0 {
        request = request.header(RANGE, format!("bytes={received}-"));
    }
    let mut response = request
        .send()
        .await
        .context(t("連不上下載伺服器", "Could not reach the download server"))?;
    if response.status() != StatusCode::PARTIAL_CONTENT {
        received = 0;
        response = response.error_for_status().context(t(
            "下載伺服器拒絕要求",
            "The download server refused the request",
        ))?;
    }
    let mut file = if received > 0 {
        File::options().append(true).open(path)?
    } else {
        File::create(path)?
    };
    let mut reported = 0;
    while let Some(chunk) = response.chunk().await.context(t(
        "下載中斷，再按一次會由中斷處繼續",
        "Download interrupted. Press again to resume.",
    ))? {
        ensure!(
            !cancel.load(Ordering::Relaxed),
            t("已暫停下載", "Download paused")
        );
        if received + chunk.len() as u64 > total {
            // Whatever this is, it is not the model, and could fill the disk.
            drop(file);
            fs::remove_file(path)?;
            bail!(t(
                "下載的檔案比預期大，已停止下載",
                "The download is larger than expected and was stopped"
            ));
        }
        file.write_all(&chunk).context(t(
            "無法寫入模型檔案，可能是磁碟空間不足",
            "Could not write the model file. The disk may be full.",
        ))?;
        received += chunk.len() as u64;
        if received - reported > total / 500 || received == total {
            reported = received;
            progress(received);
        }
    }
    Ok(())
}

pub(crate) fn sha256(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}
