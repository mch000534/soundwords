use std::fs::{self, File};
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::Serialize;
use time::{OffsetDateTime, format_description};

use crate::files::create_private;
use crate::language::t;

/// One second of 16 kHz mono 16-bit audio.
const SYNC_INTERVAL: u32 = 32_000;
/// The header holds this and its own size in 32 bits.
const LONGEST: u32 = u32::MAX - 36;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct RecordOptions {
    pub audio: bool,
    pub text: bool,
}

struct Wav {
    file: File,
    data_bytes: u32,
    synced_bytes: u32,
}

impl Wav {
    /// Keeps the header truthful as we go, so a crash still leaves a playable file.
    fn sync_header(&mut self) -> Result<()> {
        self.file.seek(SeekFrom::Start(4))?;
        self.file.write_all(&(36 + self.data_bytes).to_le_bytes())?;
        self.file.seek(SeekFrom::Start(40))?;
        self.file.write_all(&self.data_bytes.to_le_bytes())?;
        self.file
            .seek(SeekFrom::Start(44 + self.data_bytes as u64))?;
        self.file.flush()?;
        self.synced_bytes = self.data_bytes;
        Ok(())
    }
}

/// Writes one lossless audio file and/or one original-text file per listening session.
pub struct Recorder {
    wav: Option<Wav>,
    transcript: Option<BufWriter<File>>,
    wav_path: Option<PathBuf>,
    text_path: Option<PathBuf>,
    finished: bool,
}

impl Recorder {
    pub fn start(directory: &Path, options: RecordOptions) -> Result<Self> {
        if !options.audio && !options.text {
            return Ok(Self {
                wav: None,
                transcript: None,
                wav_path: None,
                text_path: None,
                finished: false,
            });
        }
        Self::start_at(&base(directory)?, options)
    }

    /// Writes files with this path, apart from their extensions.
    pub fn start_at(base: &Path, options: RecordOptions) -> Result<Self> {
        let now = now();
        let wav_path = options.audio.then(|| base.with_extension("wav"));
        let text_path = options.text.then(|| base.with_extension("txt"));

        let wav = match &wav_path {
            Some(path) => {
                let mut file = create_private(path).context(t(
                    "無法建立原文錄音",
                    "Could not create the audio recording",
                ))?;
                file.write_all(&wav_header(0))?;
                Some(Wav {
                    file,
                    data_bytes: 0,
                    synced_bytes: 0,
                })
            }
            None => None,
        };
        let transcript = match &text_path {
            Some(path) => {
                let mut writer = BufWriter::new(
                    create_private(path)
                        .context(t("無法建立原文字檔", "Could not create the transcript"))?,
                );
                writeln!(writer, "{}", t("有聲有字原文記錄", "SoundWords transcript"))?;
                let started = now.format(&format_description::parse_borrowed::<3>(
                    "[year]-[month]-[day] [hour]:[minute]:[second]",
                )?)?;
                writeln!(writer, "{}{started}", t("開始時間：", "Started: "))?;
                writeln!(writer)?;
                writer.flush()?;
                Some(writer)
            }
            None => None,
        };
        Ok(Self {
            wav,
            transcript,
            wav_path,
            text_path,
            finished: false,
        })
    }

    pub fn wav_path(&self) -> Option<&Path> {
        self.wav_path.as_deref()
    }

    pub fn text_path(&self) -> Option<&Path> {
        self.text_path.as_deref()
    }

    pub fn write_audio(&mut self, samples: &[f32]) -> Result<()> {
        let Some(wav) = &mut self.wav else {
            return Ok(());
        };
        if samples.is_empty() {
            return Ok(());
        }
        // One write per chunk, not one per sample.
        let mut pcm = Vec::with_capacity(samples.len() * 2);
        for sample in samples {
            let value = (sample.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
            pcm.extend_from_slice(&value.to_le_bytes());
        }
        let length = wav.data_bytes.checked_add(pcm.len() as u32);
        let length = length.filter(|length| *length <= LONGEST).context(t(
            "錄音超過 WAV 格式可保存的長度",
            "The recording is too long for a WAV file",
        ))?;
        wav.file
            .write_all(&pcm)
            .context(t("寫入原文錄音失敗", "Could not write the audio recording"))?;
        wav.data_bytes = length;
        if wav.data_bytes - wav.synced_bytes >= SYNC_INTERVAL {
            wav.sync_header()?;
        }
        Ok(())
    }

    pub fn write_text(&mut self, elapsed: Duration, text: &str) -> Result<()> {
        let Some(transcript) = &mut self.transcript else {
            return Ok(());
        };
        let millis = elapsed.as_millis();
        let hours = millis / 3_600_000;
        let minutes = millis / 60_000 % 60;
        let seconds = millis / 1000 % 60;
        let fraction = millis % 1000;
        writeln!(
            transcript,
            "[{hours:02}:{minutes:02}:{seconds:02}.{fraction:03}] {text}"
        )
        .context(t("寫入原文字失敗", "Could not write the transcript"))?;
        // Captions must survive a crash, so flush every line.
        transcript
            .flush()
            .context(t("保存原文字失敗", "Could not save the transcript"))
    }

    pub fn finish(&mut self) -> Result<()> {
        if self.finished {
            return Ok(());
        }
        self.finished = true;
        if let Some(transcript) = &mut self.transcript {
            transcript
                .flush()
                .context(t("保存原文字失敗", "Could not save the transcript"))?;
        }
        if let Some(wav) = &mut self.wav {
            wav.sync_header()
                .context(t("保存原文錄音失敗", "Could not save the audio recording"))?;
        }
        Ok(())
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

fn wav_header(data_bytes: u32) -> [u8; 44] {
    let mut header = [0; 44];
    header[0..4].copy_from_slice(b"RIFF");
    header[4..8].copy_from_slice(&(36 + data_bytes).to_le_bytes());
    header[8..12].copy_from_slice(b"WAVE");
    header[12..16].copy_from_slice(b"fmt ");
    header[16..20].copy_from_slice(&16u32.to_le_bytes());
    header[20..22].copy_from_slice(&1u16.to_le_bytes());
    header[22..24].copy_from_slice(&1u16.to_le_bytes());
    header[24..28].copy_from_slice(&16_000u32.to_le_bytes());
    header[28..32].copy_from_slice(&32_000u32.to_le_bytes());
    header[32..34].copy_from_slice(&2u16.to_le_bytes());
    header[34..36].copy_from_slice(&16u16.to_le_bytes());
    header[36..40].copy_from_slice(b"data");
    header[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    header
}

fn now() -> OffsetDateTime {
    OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc())
}

/// The path of a new recording, without an extension, in a folder that it creates.
pub fn base(directory: &Path) -> Result<PathBuf> {
    fs::create_dir_all(directory).context(t(
        "無法建立原文保存資料夾",
        "Could not create the recordings folder",
    ))?;
    let now = now();
    let stamp = now
        .format(&format_description::parse_borrowed::<3>(
            "[year]-[month]-[day]_[hour]-[minute]-[second]",
        )?)
        .context(t("無法建立錄音檔名", "Could not name the recording"))?;
    Ok(directory.join(format!(
        "{stamp}-{}",
        now.unix_timestamp_nanos() / 1_000_000
    )))
}

pub fn directory(data: &Path, custom: Option<&str>) -> PathBuf {
    custom
        .filter(|path| !path.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| data.join("recordings"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_ends_where_the_format_does() {
        let base = std::env::temp_dir().join(format!("st-longest-{}", std::process::id()));
        let options = RecordOptions {
            audio: true,
            text: false,
        };
        let mut recorder = Recorder::start_at(&base, options).unwrap();
        let path = recorder.wav_path().unwrap().to_owned();
        let wav = recorder.wav.as_mut().unwrap();
        (wav.data_bytes, wav.synced_bytes) = (LONGEST - 1, LONGEST - 1);
        assert!(recorder.write_audio(&[0.5; 2]).is_err());
        recorder.finish().unwrap();
        assert_eq!(fs::metadata(&path).unwrap().len(), 44, "nothing was added");
        fs::remove_file(path).unwrap();
    }
}
