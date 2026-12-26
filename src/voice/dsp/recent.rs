// Diagnostic Audio Recording: while it's on, the last five minutes of the mic (as it came in, and as it was sent) are
// kept in memory and written as two WAV files when a call's mic chain ends.
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use super::super::{audio::SAMPLE_RATE, taps};

const KEPT_SECONDS: usize = 5 * 60;
const STAGES: [(&str, &str); 2] = [("1-mic", "microphone.wav"), ("4-agc", "sent.wav")];

static ON: AtomicBool = AtomicBool::new(false);
static FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

// The folder to write to, or nothing to stop. It's made now, so it can be shown before the first recording.
pub fn set(folder: Option<PathBuf>) {
    let on = folder.is_some();
    if ON.swap(on, Ordering::Relaxed) == on {
        return;
    }
    if let Some(folder) = &folder {
        let _ = std::fs::create_dir_all(folder);
    }
    if let Ok(mut kept) = FOLDER.lock() {
        *kept = folder;
    }
}

pub struct Recent {
    kept: usize,
    // 16-bit, so five minutes of both stages is under 60 MB; allocated only once something is recorded.
    stages: [VecDeque<i16>; STAGES.len()],
}

impl Default for Recent {
    fn default() -> Self {
        Self { kept: KEPT_SECONDS * SAMPLE_RATE as usize, stages: Default::default() }
    }
}

impl Recent {
    pub fn record(&mut self, stage: &str, samples: &[f32]) {
        if !ON.load(Ordering::Relaxed) {
            return;
        }
        if let Some(at) = STAGES.iter().position(|(name, _)| *name == stage) {
            self.push(at, samples);
        }
    }

    fn push(&mut self, at: usize, samples: &[f32]) {
        let ring = &mut self.stages[at];
        ring.extend(samples.iter().map(|s| (s.clamp(-1., 1.) * f32::from(i16::MAX)) as i16));
        let over = ring.len().saturating_sub(self.kept);
        ring.drain(..over);
    }

    fn write(&mut self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        for ((_, name), ring) in STAGES.iter().zip(&mut self.stages) {
            let samples: Vec<f32> = std::mem::take(ring).into_iter().map(|s| f32::from(s) / f32::from(i16::MAX)).collect();
            std::fs::write(dir.join(name), taps::wav(&samples))?;
        }
        Ok(())
    }
}

impl Drop for Recent {
    fn drop(&mut self) {
        // A mic test or a call that never opened its mic has nothing to replace the last recording with.
        if self.stages.iter().all(VecDeque::is_empty) || !ON.load(Ordering::Relaxed) {
            return;
        }
        let folder = FOLDER.lock().ok().and_then(|folder| folder.clone());
        if let Some(Err(error)) = folder.map(|folder| self.write(&folder)) {
            eprintln!("voice: diagnostic recording: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_samples_are_kept() {
        let mut recent = Recent { kept: 3, stages: Default::default() };
        recent.push(0, &[0.1, 0.2]);
        recent.push(0, &[0.0, 1.0, -1.0]);
        assert_eq!(recent.stages[0], [0, i16::MAX, -i16::MAX]);
        assert!(recent.stages[1].is_empty());
        recent.record("1-mic", &[0.5]);
        assert_eq!(recent.stages[0].len(), 3, "nothing is taken while it's off");
    }
}
