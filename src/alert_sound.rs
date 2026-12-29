//! Short server alerts. Read only the chosen clip from the installed game.
//! A single worker owns WinMM and keeps only the latest pending request.
use std::cell::OnceCell;
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use smol::channel::{self, Receiver, Sender};
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::MediaSourceStream;
use symphonia::default::{formats::OggReader, get_codecs};
use windows_sys::Win32::Media::Audio::{
    PlaySoundW, SND_ALIAS, SND_ASYNC, SND_MEMORY, SND_NODEFAULT, SND_SYSTEM,
};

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

/// The announcer's volume in percent. Silence is a sound of its own.
pub const VOLUMES: std::ops::RangeInclusive<u8> = 5..=100;
pub const FULL_VOLUME: u8 = 100;

/// Bytes before the samples in what `decode` returns.
const HEADER: usize = 44;

/// PlaySoundW has no volume, so the samples themselves are made quieter. The
/// square of the percentage: loudness is heard by ratio, and a linear scale
/// would change next to nothing over its upper half.
fn set_volume(wave: &mut [u8], percent: u8) {
    if percent >= FULL_VOLUME {
        return;
    }
    let full = i32::from(FULL_VOLUME).pow(2);
    let gain = i32::from(percent).pow(2);
    for sample in wave[HEADER..].as_chunks_mut::<2>().0 {
        let quieter = i32::from(i16::from_le_bytes(*sample)) * gain / full;
        *sample = (quieter as i16).to_le_bytes();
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
                wave.len() <= HEADER + bytes_per_second as usize * 10,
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

#[derive(Default)]
pub(crate) struct Player(OnceCell<Sender<Request>>);

struct Request {
    sound: Sound,
    voice: Voice,
    volume: u8,
    base: Option<PathBuf>,
    preview: bool,
}

impl Player {
    fn request(&self, request: Request, start: impl FnOnce(Receiver<Request>)) {
        let requests = self.0.get_or_init(|| {
            let (send, receive) = channel::bounded(1);
            start(receive);
            send
        });
        // Replace an unprocessed click even while the worker is decoding.
        let _ = requests.force_send(request);
    }
}

impl QzApp {
    pub(crate) fn play_watch_sound(&self, preview: bool) {
        let sound = self.prefs.watch_sound;
        if sound == Sound::Silent {
            return;
        }
        self.watch_audio.request(
            Request {
                sound,
                voice: self.prefs.watch_voice,
                volume: self.prefs.watch_volume,
                base: self.install.as_ref().map(|install| install.base()),
                preview,
            },
            |receive| self.work(move |tx| play_requests(receive, tx)),
        );
    }
}

fn quiet() -> bool {
    use windows_sys::Win32::UI::Shell::*;
    let mut state = 0;
    // SAFETY: the shell writes a single notification state to our local.
    (unsafe { SHQueryUserNotificationState(&mut state) == 0 })
        && matches!(
            state,
            QUNS_BUSY
                | QUNS_RUNNING_D3D_FULL_SCREEN
                | QUNS_PRESENTATION_MODE
                | QUNS_QUIET_TIME
                | QUNS_NOT_PRESENT
        )
}

/// WinMM borrows a memory sound until it finishes or we stop it. A system
/// sound uses a static alias and needs no buffer.
struct Playing {
    _wave: Option<Vec<u8>>,
}

impl Playing {
    fn start(wave: Option<Vec<u8>>) -> Option<Self> {
        let (source, flags) = match &wave {
            Some(data) => (data.as_ptr().cast(), SND_MEMORY | SND_NODEFAULT),
            None => (
                windows_sys::w!("SystemNotification"),
                SND_ALIAS | SND_SYSTEM,
            ),
        };
        // SAFETY: the WAVE allocation stays alive and unchanged through Drop.
        let ok = unsafe { PlaySoundW(source, std::ptr::null_mut(), flags | SND_ASYNC) };
        if ok != 0 {
            Some(Self { _wave: wave })
        } else {
            None
        }
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        // SAFETY: a null source stops the process's async sound before the
        // allocation is released. Only this worker calls PlaySoundW.
        unsafe { PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0) };
    }
}

fn play_requests(requests: Receiver<Request>, tx: &Sender<Msg>) {
    let mut playing: Option<Playing> = None;
    while let Ok(Request {
        sound,
        voice,
        volume,
        base,
        preview,
    }) = requests.recv_blocking()
    {
        if !preview && quiet() {
            continue;
        }
        drop(playing.take());
        let clip = sound.clip();
        let wave = clip.and_then(|clip| {
            base.as_deref()
                .context("game not installed")
                .and_then(|base| voice.load(base, clip))
                .inspect_err(|e| log::warn!("announcer {voice:?} {clip}: {e:#}"))
                .ok()
        });
        if !requests.is_empty() || requests.is_closed() {
            continue;
        }
        playing = wave.and_then(|mut data| {
            set_volume(&mut data, volume);
            Playing::start(Some(data))
        });
        let fallback = clip.is_some() && playing.is_none();
        if playing.is_none() {
            playing = Playing::start(None);
        }
        if preview && (playing.is_none() || fallback) {
            let msg = if playing.is_some() {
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rapid_previews_share_one_worker_and_only_the_latest_waits() {
        let player = Player::default();
        let mut pending = None;
        let request = |sound| Request {
            sound,
            voice: Voice::Standard,
            volume: FULL_VOLUME,
            base: None,
            preview: true,
        };
        player.request(request(Sound::Prepare), |rx| pending = Some(rx));
        let pending = pending.unwrap();
        assert_eq!(pending.try_recv().unwrap().sound, Sound::Prepare);
        for sound in [Sound::Excellent, Sound::Fight, Sound::Perfect] {
            player.request(request(sound), |_| panic!("started another worker"));
        }
        assert_eq!(pending.try_recv().unwrap().sound, Sound::Perfect);
        assert!(pending.is_empty());
        drop(player);
        assert!(pending.is_closed());
    }

    #[test]
    #[ignore = "requires a Windows audio device and the installed game"]
    fn three_previews_can_interrupt_a_clip_without_waiting_for_it_to_finish() {
        let base = std::env::var("QZ_TEST_BASE").unwrap();
        let mut silent = Voice::Standard
            .load(Path::new(&base), "prepare_to_fight.ogg")
            .unwrap();
        silent[44..].fill(0);
        let rate = u32::from_le_bytes(silent[28..32].try_into().unwrap());
        let length = std::time::Duration::from_secs_f64((silent.len() - 44) as f64 / rate as f64);
        let start = std::time::Instant::now();
        for _ in 0..3 {
            let _playing = Playing::start(Some(silent.clone())).expect("start WinMM");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let elapsed = start.elapsed();
        println!("Three starts and stops took {elapsed:?}, one clip lasts {length:?}");
        assert!(elapsed < length);
    }

    #[test]
    fn volume_scales_the_samples_and_leaves_the_header() {
        let samples = [i16::MIN, -1000, 0, 1000, i16::MAX];
        let mut wave = vec![0xab; HEADER];
        wave.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
        let at = |percent| {
            let mut wave = wave.clone();
            set_volume(&mut wave, percent);
            assert_eq!(wave[..HEADER], [0xab; HEADER]);
            let (samples, rest) = wave[HEADER..].as_chunks::<2>();
            assert!(rest.is_empty());
            samples
                .iter()
                .map(|s| i16::from_le_bytes(*s))
                .collect::<Vec<_>>()
        };
        assert_eq!(at(100), samples);
        assert_eq!(at(50), [-8192, -250, 0, 250, 8191]);
        assert_eq!(at(0), [0; 5]);
        // Even the lowest setting is heard.
        assert!(at(*VOLUMES.start())[4] > 0);
    }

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
