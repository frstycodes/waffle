// Plays a video file of nearly any kind: read as it's needed, its picture and sound decoded a little ahead on their own
// thread, and each picture shown when the sound reaches its time.
use std::{
    sync::{Arc, OnceLock, mpsc},
    time::{Duration, Instant},
};

use gpui_kit::RenderImage;
use rodio::mixer::Mixer;

mod av1;
mod avi;
mod decoder;
mod demux;
mod engine;
mod mkv;
mod mkv_entry;
mod mp4;
mod mp4_entry;
mod nal;
mod pixels;
mod software;
mod sound;
mod source;
mod speaker;
mod subtitles;
mod tracks;
mod ts;
#[cfg(target_os = "windows")]
mod mf;
#[cfg(target_os = "macos")]
mod vt;
#[cfg(any(target_os = "windows", test))]
mod whole;

use demux::{Kind, Micros, Track};
use engine::Shared;
pub use engine::{Failure, still};
pub use source::Source;
#[cfg(any(target_os = "windows", test))]
pub use whole::{SOUND_RATE, Whole};
use tracks::Chosen;

pub struct Playback {
    shared: Arc<Shared>,
    // lint-allow(unbounded-growth): set once when the file opens; its demuxer caps how many
    tracks: Vec<Track>,
    chosen: Chosen,
    start: Micros,
    end: Micros,
    // Out of pictures or sound to play since.
    starved: Option<Instant>,
}

// A sound or subtitle track to pick from.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub track: usize,
    pub label: String,
    pub chosen: bool,
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.shared.quit();
    }
}

impl Playback {
    // Blocking (reads the start of the file and opens the audio device): call off the UI thread.
    pub fn open(source: Arc<Source>) -> Result<Self, Failure> {
        Self::with(source, mixer())
    }

    fn with(source: Arc<Source>, mixer: Option<Mixer>) -> Result<Self, Failure> {
        let engine::Opened { shared, tracks, chosen, start, end } = engine::open(source, mixer)?;
        Ok(Self { shared, tracks, chosen, start, end, starved: None })
    }

    // Zero where the file doesn't say, as with a stream cut short.
    pub fn duration(&self) -> Duration {
        micros(self.end - self.start)
    }

    pub fn position(&self) -> Duration {
        let at = micros(self.shared.lock().clock.at(Instant::now()) - self.start);
        if self.end > self.start { at.min(self.duration()) } else { at }
    }

    pub fn is_playing(&self) -> bool {
        self.shared.lock().playing
    }

    // Waiting for the picture a seek landed on.
    pub fn is_seeking(&self) -> bool {
        let state = self.shared.lock();
        state.failed.is_none() && (state.fresh || !state.landed)
    }

    // Playing, but with nothing to show or hear for a moment now: the network or the decoder is behind.
    pub fn is_starved(&self) -> bool {
        self.starved.is_some_and(|since| since.elapsed() > Duration::from_millis(400))
    }

    pub fn is_ended(&self) -> bool {
        let state = self.shared.lock();
        let heard = state.speaker.as_ref().is_none_or(|speaker| speaker.is_done());
        state.over && state.landed && state.drawn.is_empty() && heard && state.clock.at(Instant::now()) >= self.end
    }

    pub fn failure(&self) -> Option<Failure> {
        self.shared.lock().failed.clone()
    }

    pub fn play(&mut self) {
        if self.is_ended() {
            self.seek(Duration::ZERO);
        }
        self.set_playing(true);
    }

    pub fn pause(&mut self) {
        self.set_playing(false);
    }

    fn set_playing(&self, on: bool) {
        let mut state = self.shared.lock();
        state.playing = on;
        state.run();
        drop(state);
        self.shared.nudge();
    }

    pub fn seek(&mut self, at: Duration) {
        let mut to = self.start + at.as_micros() as Micros;
        if self.end > self.start {
            to = to.min(self.end);
        }
        self.shared.jump(to);
    }

    pub fn set_volume(&self, volume: f32) {
        let mut state = self.shared.lock();
        state.volume = volume;
        if let Some(speaker) = &state.speaker {
            speaker.volume(volume);
        }
    }

    // The picture to show now, when it's changed: the latest one due, skipping any the clock has passed.
    pub fn poll(&mut self) -> Option<Arc<RenderImage>> {
        let now = Instant::now();
        let mut state = self.shared.lock();
        let hungry = (state.playing || !state.landed) && !state.over && !(state.landed && !state.drawn.is_empty());
        if state.playing && state.landed {
            match state.speaker.as_ref().map(|speaker| speaker.position()) {
                Some(heard) => state.clock.follow(heard, now),
                // With no sound to follow, time stands still until there's a picture to go with it.
                None => state.clock.run(!hungry, now),
            }
        }
        let at = state.clock.at(now);
        let mut shown = None;
        if state.landed {
            while state.drawn.front().is_some_and(|picture| picture.pts <= at || state.fresh) {
                state.fresh = false;
                shown = state.drawn.pop_front();
            }
            // Over without a picture after a jump past the last one.
            state.fresh &= !state.over;
        }
        let failed = state.failed.is_some();
        drop(state);
        self.starved = if hungry && !failed { self.starved.or(Some(now)) } else { None };
        let shown = shown?;
        self.shared.nudge();
        Some(Arc::new(RenderImage::new([image::Frame::new(shown.image)])))
    }

    // What's said right now, in the chosen subtitles.
    pub fn subtitle(&self) -> Option<String> {
        let state = self.shared.lock();
        state.cues.get(self.chosen.text?)?.at(state.clock.at(Instant::now()))
    }

    // The codec of a sound track that can't be heard here, when that's all there is.
    pub fn unheard(&self) -> Option<&str> {
        self.chosen.unheard.as_deref()
    }

    pub fn sounds(&self) -> Vec<Choice> {
        self.choices(self.chosen.audio, tracks::plays)
    }

    pub fn subtitles(&self) -> Vec<Choice> {
        self.choices(self.chosen.text, |track| matches!(track.kind, Kind::Text { .. }))
    }

    fn choices(&self, chosen: Option<usize>, wanted: fn(&Track) -> bool) -> Vec<Choice> {
        let wanted = self.tracks.iter().enumerate().filter(|(_, track)| wanted(track));
        wanted.enumerate().map(|(n, (i, track))| Choice { track: i, label: tracks::label(track, n + 1), chosen: chosen == Some(i) }).collect()
    }

    pub fn choose_sound(&mut self, track: usize) {
        if self.chosen.audio != Some(track) {
            self.chosen.audio = Some(track);
            let at = {
                let mut state = self.shared.lock();
                state.audio = Some(track);
                state.clock.at(Instant::now())
            };
            self.shared.jump(at);
        }
    }

    // None for no subtitles.
    pub fn choose_subtitles(&mut self, track: Option<usize>) {
        self.chosen.text = track;
    }
}

fn micros(time: Micros) -> Duration {
    Duration::from_micros(time.max(0) as u64)
}

// One output stream for every video, opened on first use. Its device handle has to stay on the thread
// that opened it on some platforms, so that thread keeps it for the life of the app.
pub(crate) fn mixer() -> Option<Mixer> {
    static MIXER: OnceLock<Option<Mixer>> = OnceLock::new();
    MIXER
        .get_or_init(|| {
            let (send, receive) = mpsc::channel();
            std::thread::Builder::new()
                .name("video-audio".into())
                .spawn(move || {
                    let Ok(mut sink) = rodio::DeviceSinkBuilder::open_default_sink() else { return drop(send.send(None)) };
                    sink.log_on_drop(false);
                    let _ = send.send(Some(sink.mixer().clone()));
                    loop {
                        std::thread::park();
                    }
                })
                .ok()?;
            receive.recv().ok().flatten()
        })
        .clone()
}

// How Discord writes a video's times: m:ss, with hours only when there are some.
pub fn time_label(at: Duration) -> String {
    let s = at.as_secs();
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIP: &[u8] = include_bytes!("../testdata/video-aac.mp4");

    fn open(clip: &'static [u8]) -> Playback {
        Playback::with(Source::memory(clip.into()), None).expect("opens")
    }

    // Waits for a jump's picture and says when it's from.
    fn landed(playback: &mut Playback) -> Micros {
        let began = Instant::now();
        loop {
            let front = playback.shared.lock().drawn.front().map(|picture| picture.pts);
            if let Some(front) = front.filter(|_| !playback.shared.lock().landed || playback.is_seeking())
                && playback.poll().is_some()
            {
                return front;
            }
            assert!(began.elapsed() < Duration::from_secs(20), "no picture: {:?}", playback.failure());
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn a_seek_lands_on_the_picture_on_screen_then() {
        let mut playback = open(CLIP);
        assert_eq!(playback.duration().as_secs(), 2);
        assert_eq!(landed(&mut playback), playback.start);
        playback.seek(Duration::from_millis(1450));
        assert_eq!(landed(&mut playback), playback.start + 1_400_000);
        assert!(!playback.is_seeking() && !playback.is_playing());
        assert_eq!(playback.position(), Duration::from_millis(1450));
        playback.seek(Duration::from_millis(100));
        assert_eq!(landed(&mut playback), playback.start + 100_000);
    }

    #[test]
    fn it_plays_to_the_end_and_starts_over() {
        let mut playback = open(CLIP);
        playback.seek(Duration::from_millis(1700));
        playback.play();
        let began = Instant::now();
        while !playback.is_ended() {
            playback.poll();
            assert!(began.elapsed() < Duration::from_secs(20), "never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
        playback.pause();
        playback.play();
        assert!(playback.position() < Duration::from_millis(500));
    }

    #[test]
    fn what_cant_play_says_so() {
        assert!(Playback::with(Source::memory(b"plainly not a video, however long it goes on".as_slice().into()), None).is_err());
        assert!(Playback::with(Source::memory(CLIP[..CLIP.len() / 4].into()), None).is_err());
    }

    #[test]
    fn an_mkv_offers_its_tracks_and_says_its_lines() {
        let mut playback = open(include_bytes!("../testdata/tracks.mkv"));
        let named = |choices: Vec<Choice>| choices.into_iter().map(|choice| (choice.label, choice.chosen)).collect::<Vec<_>>();
        assert_eq!(named(playback.sounds()), [("English".into(), true), ("Japanese, Commentary".into(), false)]);
        assert_eq!(named(playback.subtitles()), [("English".into(), true), ("German".into(), false)]);
        playback.seek(Duration::from_millis(8500));
        landed(&mut playback);
        assert_eq!(playback.subtitle().as_deref(), Some("I'll put the iron back on."));
        let german = playback.subtitles()[1].track;
        playback.choose_subtitles(Some(german));
        assert_eq!(playback.subtitle().as_deref(), Some("Ich heize das Eisen wieder an."));
        playback.choose_subtitles(None);
        assert_eq!(playback.subtitle(), None);
    }

    #[test]
    fn an_unknown_codec_is_named() {
        let failure = Playback::with(Source::memory(include_bytes!("../testdata/ffv1.mkv").as_slice().into()), None).err();
        assert_eq!(failure, Some(Failure::Codec("FFV1".into())));
        assert!(still(Source::memory(include_bytes!("../testdata/tracks.mkv").as_slice().into())).is_some());
    }

    #[test]
    fn labels_times_like_discord() {
        assert_eq!(time_label(Duration::from_millis(4_900)), "0:04");
        assert_eq!(time_label(Duration::from_secs(75)), "1:15");
        assert_eq!(time_label(Duration::from_secs(3_725)), "1:02:05");
    }
}
