//! Installs the Qwen3-ASR model that the user links to on Hugging Face.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::Value;

use crate::language::t;
use crate::model::{Archive, Progress, fetch, sha256, unpack};

pub const SITE: &str = "https://huggingface.co";
/// Used until the user enters another one.
pub const DEFAULT: &str = "AFewWordsFromLeo/Qwen3-ASR-1.7B-Cantonese-HK-MLX-8bit";

/// MLX's compiled Metal code, from its official Python package. It is large, so it comes with the
/// first model instead of the app. It must match the MLX release in `swift/mlx/Package.swift`.
pub const METAL: Archive<'static> = Archive {
    url: "https://files.pythonhosted.org/packages/e7/a3/d8420d6f61fb704fd14be453eb1993baa01310155783c128739db3d7acd7/mlx_metal-0.32.5-py3-none-macosx_26_0_arm64.whl",
    sha256: "b63657c86bcdce634536717b2415464da7b944ef09134cb96e90b3dc8ad043eb",
    size: 80_318_564,
};
const METAL_FILE: &str = "mlx-0.32.5.metallib";

/// Files the engine reads besides the weights.
const FILES: [&str; 3] = ["config.json", "vocab.json", "tokenizer_config.json"];

/// A model on Hugging Face.
#[derive(Debug, Clone, PartialEq)]
pub struct Repo {
    owner: String,
    name: String,
}

impl Repo {
    /// Accepts a link to the model's page or just `owner/name`; empty means the default model.
    pub fn parse(link: &str) -> Result<Self> {
        let link = match link.trim() {
            "" => DEFAULT,
            link => link,
        };
        let path = link
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_start_matches("www.");
        let path = path
            .strip_prefix("huggingface.co/")
            .or_else(|| path.strip_prefix("hf.co/"))
            .unwrap_or(path);
        let path = path.split(['?', '#']).next().unwrap_or_default();
        let parts: Vec<&str> = path.trim_end_matches('/').split('/').collect();
        // These become a folder name, so nothing else may get through.
        let valid = |part: &str| {
            !part.is_empty()
                && !part.starts_with('.')
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        };
        match parts[..] {
            [owner, name] | [owner, name, "tree", "main"] if valid(owner) && valid(name) => {
                Ok(Self {
                    owner: owner.into(),
                    name: name.into(),
                })
            }
            _ => bail!(t(
                "這不是 Hugging Face 模型連結。格式是 https://huggingface.co/作者/模型",
                "This is not a link to a Hugging Face model. It should look like https://huggingface.co/author/model"
            )),
        }
    }

    /// The model in one of the folders that `folder` names. Hugging Face allows no `--` in names.
    fn of_folder(name: &str) -> Option<Self> {
        let (owner, name) = name.split_once("--")?;
        Self::parse(&format!("{owner}/{name}")).ok()
    }

    /// What `parse` turns into this model, and the settings keep: empty for the default one.
    pub fn link(&self) -> String {
        let Self { owner, name } = self;
        if format!("{owner}/{name}") == DEFAULT {
            String::new()
        } else {
            format!("{SITE}/{owner}/{name}")
        }
    }

    pub fn title(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }

    pub fn folder(&self, data: &Path) -> PathBuf {
        data.join("mlx")
            .join(format!("{}--{}", self.owner, self.name))
    }
}

/// The Metal code that belongs to a model folder.
pub fn metal_library(model: &Path) -> PathBuf {
    model.with_file_name(METAL_FILE)
}

/// The folder only appears once every file has been downloaded and verified.
pub fn installed(model: &Path) -> bool {
    model.is_dir() && metal_library(model).is_file()
}

/// Every model that has been downloaded, by name.
pub fn downloaded(data: &Path) -> Vec<Repo> {
    let mut repos: Vec<Repo> = fs::read_dir(data.join("mlx"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| Repo::of_folder(entry.file_name().to_str()?))
        // An unfinished download has a folder as well, but that keeps its version in a file.
        .filter(|repo| {
            let folder = repo.folder(data);
            installed(&folder) && !folder.join("version").exists()
        })
        .collect();
    repos.sort_by_key(Repo::title);
    repos
}

#[derive(Deserialize)]
struct Listing {
    sha: String,
    siblings: Vec<Sibling>,
}

#[derive(Deserialize)]
struct Sibling {
    rfilename: String,
    size: Option<u64>,
    lfs: Option<Lfs>,
}

#[derive(Deserialize)]
struct Lfs {
    sha256: String,
}

/// Downloads the model and, the first time, MLX's Metal code. Continues an interrupted download.
pub async fn install(
    site: &str,
    metal: &Archive<'_>,
    repo: &Repo,
    data: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(Progress),
) -> Result<()> {
    let target = repo.folder(data);
    let Repo { owner, name } = repo;
    let listing = list(&format!("{site}/api/models/{owner}/{name}?blobs=true")).await?;
    let files: Vec<&Sibling> = listing
        .siblings
        .iter()
        .filter(|file| {
            let name = file.rfilename.as_str();
            FILES.contains(&name) || (name.ends_with(".safetensors") && !name.contains(['/', '\\']))
        })
        .collect();
    let weights = files.iter().filter(|file| file.lfs.is_some()).count();
    ensure!(
        FILES
            .iter()
            .all(|needed| files.iter().any(|file| file.rfilename == *needed))
            && weights > 0,
        unsupported()
    );

    // An unfinished download of an older version of the model is of no use.
    let partial = target.with_file_name(format!("{owner}--{name}.download"));
    let version = partial.join("version");
    if fs::read_to_string(&version).ok().as_deref() != Some(&listing.sha) {
        if partial.exists() {
            fs::remove_dir_all(&partial)?;
        }
        fs::create_dir_all(&partial)?;
        fs::write(&version, &listing.sha)?;
    }

    let library = metal_library(&target);
    let needs_metal = !library.is_file();
    let size = |file: &Sibling| file.size.unwrap_or(0);
    let total =
        files.iter().map(|file| size(file)).sum::<u64>() + if needs_metal { metal.size } else { 0 };
    let mut done = 0;

    // The small files come first, as they tell whether the rest is worth downloading.
    let mut ordered = files;
    ordered.sort_by_key(|file| (file.lfs.is_some(), size(file)));
    let mut checked = false;
    for file in ordered {
        if file.lfs.is_some() && !checked {
            check(&partial.join("config.json"))?;
            checked = true;
        }
        let archive = Archive {
            url: &format!(
                "{site}/{owner}/{name}/resolve/{}/{}",
                listing.sha, file.rfilename
            ),
            sha256: file.lfs.as_ref().map_or("", |lfs| &lfs.sha256),
            size: size(file),
        };
        let path = partial.join(&file.rfilename);
        fetch(&archive, &path, cancel, &mut |received| {
            progress(Progress::Downloading {
                received: done + received,
                total,
            })
        })
        .await?;
        if file.lfs.is_some() {
            progress(Progress::Verifying);
            verify(&archive, &path)?;
        }
        done += archive.size;
    }

    if needs_metal {
        let download = library.with_extension("download");
        fetch(metal, &download, cancel, &mut |received| {
            progress(Progress::Downloading {
                received: done + received,
                total,
            })
        })
        .await?;
        progress(Progress::Verifying);
        verify(metal, &download)?;
        progress(Progress::Extracting);
        let unpacked = library.with_extension("unpacked");
        // Python packages are zip files, which macOS's tar also reads.
        unpack(&download, &unpacked, &["mlx/lib/mlx.metallib"]).await?;
        fs::rename(unpacked.join("mlx/lib/mlx.metallib"), &library)?;
        fs::remove_dir_all(&unpacked)?;
        fs::remove_file(&download)?;
    }
    fs::remove_file(&version)?;
    fs::rename(&partial, &target)?;
    Ok(())
}

/// Deletes a model, or what was downloaded of it.
pub fn remove(repo: &Repo, data: &Path) -> Result<()> {
    let folder = repo.folder(data);
    if folder.is_dir() {
        fs::remove_dir_all(folder)?;
    }
    Ok(())
}

async fn list(url: &str) -> Result<Listing> {
    let response = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?
        .get(url)
        .send()
        .await
        .context(t("連不上 Hugging Face", "Could not reach Hugging Face"))?;
    // Hugging Face answers 401 for models that do not exist, too.
    ensure!(
        !matches!(response.status().as_u16(), 401 | 403 | 404),
        t(
            "找不到這個模型，或者它不是公開的",
            "This model does not exist or is not public"
        )
    );
    response
        .error_for_status()
        .context(t(
            "Hugging Face 拒絕要求",
            "Hugging Face refused the request",
        ))?
        .json()
        .await
        .context(t(
            "看不懂 Hugging Face 的回覆",
            "Could not understand the reply from Hugging Face",
        ))
}

fn unsupported() -> &'static str {
    t(
        "不支援這個模型。只可使用 Qwen3-ASR 的 MLX 或原版 safetensors 模型，不支援 GGUF、ONNX 或其他語音模型。",
        "This model is not supported. Only Qwen3-ASR models in MLX or the original safetensors format work, not GGUF, ONNX or other speech models.",
    )
}

/// Refuses other kinds of models before gigabytes of them are downloaded.
fn check(config: &Path) -> Result<()> {
    let config: Value = serde_json::from_slice(&fs::read(config)?).context(unsupported())?;
    let affine = config["quantization"]["mode"]
        .as_str()
        .is_none_or(|mode| mode == "affine");
    ensure!(
        config["model_type"] == "qwen3_asr"
            && config["thinker_config"]["audio_config"].is_object()
            // Other tools store their compressed weights differently.
            && (config["quantization_config"].is_null() || config["quantization"].is_object())
            && affine,
        unsupported()
    );
    Ok(())
}

fn verify(archive: &Archive<'_>, path: &Path) -> Result<()> {
    if sha256(path)? != archive.sha256 {
        fs::remove_file(path)?;
        bail!(t(
            "下載的模型檔案損壞，請重新下載",
            "The downloaded model is damaged. Please download it again."
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_recognized() {
        let expected = Repo {
            owner: "mlx-community".into(),
            name: "Qwen3-ASR-0.6B-4bit".into(),
        };
        for link in [
            "https://huggingface.co/mlx-community/Qwen3-ASR-0.6B-4bit",
            " https://huggingface.co/mlx-community/Qwen3-ASR-0.6B-4bit/tree/main ",
            "http://hf.co/mlx-community/Qwen3-ASR-0.6B-4bit/?library=mlx#usage",
            "huggingface.co/mlx-community/Qwen3-ASR-0.6B-4bit",
            "mlx-community/Qwen3-ASR-0.6B-4bit",
        ] {
            assert_eq!(Repo::parse(link).unwrap(), expected, "{link}");
        }
        assert_eq!(Repo::parse(" ").unwrap(), Repo::parse(DEFAULT).unwrap());
    }

    #[test]
    fn anything_else_is_refused() {
        for link in [
            "https://example.com/owner/model",
            "https://huggingface.co/model",
            "https://huggingface.co/datasets/owner/name",
            "https://huggingface.co/owner/name/tree/other",
            "../../Library",
            "owner/..",
            "owner/a b",
        ] {
            assert!(Repo::parse(link).is_err(), "{link}");
        }
    }
}
