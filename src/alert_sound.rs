//! Short server alerts. Read only the chosen clip from the installed game.
//! The PK3, decoder and synchronous WinMM call stay on a worker thread.
use std::io::{BufReader, Cursor, Read};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::MediaSourceStream;
use symphonia::default::{formats::OggReader, get_codecs};

use crate::app::{Msg, QzApp};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sound {
    #[default]
    Fight,
    Prepare,
    Excellent,
    Impressive,
    Perfect,
    System,
    Silent,
}

impl Sound {
    pub const ALL: [Self; 7] = [
        Self::Fight,
        Self::Prepare,
        Self::Excellent,
        Self::Impressive,
        Self::Perfect,
        Self::System,
        Self::Silent,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fight => "Fight!",
            Self::Prepare => "Prepare to fight!",
            Self::Excellent => "Excellent!",
            Self::Impressive => "Impressive!",
            Self::Perfect => "Perfect!",
            Self::System => tr!("Windows sound", "Системный звук"),
            Self::Silent => tr!("Silent", "Без звука"),
        }
    }

    pub fn clip(self) -> Option<&'static str> {
        Some(match self {
            Self::Fight => "fight.ogg",
            Self::Prepare => "prepare_to_fight.ogg",
            Self::Excellent => "excellent1.ogg",
            Self::Impressive => "impressive1.ogg",
            Self::Perfect => "perfect.ogg",
            Self::System | Self::Silent => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Voice {
    #[default]
    Standard,
    Evil,
    Female,
    Classic,
}

impl Voice {
    pub const ALL: [Self; 4] = [Self::Standard, Self::Evil, Self::Female, Self::Classic];

    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => tr!("Standard", "Стандартный"),
            Self::Evil => tr!("Evil", "Зловещий"),
            Self::Female => tr!("Female", "Женский"),
            Self::Classic => tr!("Classic", "Классический"),
        }
    }

    fn load(self, base: &Path, clip: &str) -> Result<Vec<u8>> {
        let (pak, folder) = match self {
            Self::Standard => ("pak00.pk3", "vo"),
            Self::Evil => ("pak00.pk3", "vo_evil"),
            Self::Female => ("pak00.pk3", "vo_female"),
            Self::Classic => ("pak01.pk3", "vo_classic"),
        };
        let path = format!("sound/{folder}/{clip}");
        let file = std::fs::File::open(base.join(pak)).context(pak)?;
        let mut archive = zip::ZipArchive::new(BufReader::new(file))?;
        let mut data = Vec::new();
        const LIMIT: u64 = 512 * 1024;
        archive
            .by_name(&path)?
            .take(LIMIT + 1)
            .read_to_end(&mut data)?;
        ensure!(data.len() as u64 <= LIMIT, "oversized announcer clip");
        decode(data)
    }
}

/// A PCM WAVE in memory for PlaySoundW. Keep the samples bounded even if
/// the local PK3 has been modified.
fn decode(data: Vec<u8>) -> Result<Vec<u8>> {
    let stream = MediaSourceStream::new(Box::new(Cursor::new(data)), Default::default());
    let mut reader = OggReader::try_new(stream, FormatOptions::default())?;
    let (id, params) = reader
        .tracks()
        .iter()
        .find_map(|track| Some((track.id, track.codec_params.as_ref()?.audio()?)))
        .context("missing audio track")?;
    let mut decoder = get_codecs().make_audio_decoder(params, &Default::default())?;
    let params = decoder.codec_params();
    let rate = params.sample_rate.context("missing sample rate")?;
    let channels = params
        .channels
        .as_ref()
        .context("missing channels")?
        .count();
    ensure!(
        (8000..=96000).contains(&rate) && (1..=2).contains(&channels),
        "unsupported audio format"
    );
    let channels = channels as u16;
    let bytes_per_second = rate * u32::from(channels) * 2;
    let mut wave = Vec::from(*b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0");
    wave.extend(channels.to_le_bytes());
    wave.extend(rate.to_le_bytes());
    wave.extend(bytes_per_second.to_le_bytes());
    wave.extend((channels * 2).to_le_bytes());
    wave.extend(*b"\x10\0data\0\0\0\0");
    let mut samples: Vec<i16> = Vec::new();
    while let Some(packet) = reader.next_packet()? {
        if packet.track_id == id {
            let decoded = decoder.decode(&packet)?;
            samples.clear();
            decoded.copy_to_vec_interleaved(&mut samples);
            wave.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
            ensure!(
                wave.len() <= 44 + bytes_per_second as usize * 10,
                "clip too long"
            );
        }
    }
    let size = wave.len() as u32;
    ensure!(size > 44, "empty clip");
    wave[4..8].copy_from_slice(&(size - 8).to_le_bytes());
    wave[40..44].copy_from_slice(&(size - 44).to_le_bytes());
    Ok(wave)
}

impl QzApp {
    pub(crate) fn play_watch_sound(&self, preview: bool) {
        let sound = self.prefs.watch_sound;
        if sound == Sound::Silent {
            return;
        }
        let voice = self.prefs.watch_voice;
        let base = self.install.as_ref().map(|install| install.base());
        self.work(move |tx| {
            use windows_sys::Win32::Media::Audio::*;
            use windows_sys::Win32::UI::Shell::*;
            let mut state = 0;
            // SAFETY: the shell writes a single notification state to our local.
            if !preview
                && unsafe { SHQueryUserNotificationState(&mut state) } == 0
                && matches!(
                    state,
                    QUNS_BUSY
                        | QUNS_RUNNING_D3D_FULL_SCREEN
                        | QUNS_PRESENTATION_MODE
                        | QUNS_QUIET_TIME
                        | QUNS_NOT_PRESENT
                )
            {
                return;
            }
            let mut fallback = false;
            if let Some(clip) = sound.clip() {
                let result = base
                    .as_deref()
                    .context("game not installed")
                    .and_then(|base| voice.load(base, clip));
                match result {
                    Ok(wave) => {
                        // SAFETY: SND_MEMORY takes a complete WAVE, held until synchronous playback returns.
                        if unsafe {
                            PlaySoundW(
                                wave.as_ptr().cast(),
                                std::ptr::null_mut(),
                                SND_MEMORY | SND_SYNC | SND_NODEFAULT,
                            )
                        } != 0
                        {
                            return;
                        }
                    }
                    Err(e) => log::warn!("announcer {voice:?} {clip}: {e:#}"),
                }
                fallback = true;
            }
            // SAFETY: static, NUL-terminated Windows sound event name.
            let ok = unsafe {
                PlaySoundW(
                    windows_sys::w!("SystemNotification"),
                    std::ptr::null_mut(),
                    SND_ALIAS | SND_SYNC | SND_SYSTEM,
                )
            } != 0;
            if preview && (!ok || fallback) {
                let msg = if ok {
                    tr!(
                        "Announcer unavailable. Played the Windows sound.",
                        "Голос анонсера недоступен. Воспроизведён системный звук."
                    )
                } else {
                    tr!(
                        "Could not play the notification sound.",
                        "Не удалось воспроизвести звук уведомления."
                    )
                };
                let _ = tx.send_blocking(Msg::SoundPreviewError(msg.into()));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_audio_is_rejected() {
        assert!(decode(b"not an ogg".to_vec()).is_err());
        assert!(Sound::System.clip().is_none());
        assert!(Sound::Silent.clip().is_none());
    }

    #[test]
    #[ignore = "requires Quake Zero with both base packs, set QZ_TEST_BASE to baseqz"]
    fn installed_announcer_clips_decode() {
        let base = std::env::var("QZ_TEST_BASE").unwrap();
        for voice in Voice::ALL {
            for clip in Sound::ALL.into_iter().filter_map(Sound::clip) {
                let wave = voice.load(Path::new(&base), clip).unwrap();
                assert_eq!(&wave[..4], b"RIFF");
                assert_eq!(&wave[8..16], b"WAVEfmt ");
                assert_eq!(
                    u32::from_le_bytes(wave[40..44].try_into().unwrap()) as usize,
                    wave.len() - 44
                );
                assert!(wave[44..].iter().any(|&v| v != 0), "{voice:?} {clip}");
            }
        }
    }
}
