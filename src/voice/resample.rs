// Streaming sample-rate conversion for interleaved stereo: a windowed-sinc filter, after libwebrtc's
// SincResampler (common_audio/resampler/sinc_resampler.cc). It keeps what the new rate can carry and removes
// the rest, which linear interpolation folds back into the voice as metallic tones.

// Input samples either side of an output sample when raising the rate; lowering it widens the filter.
const HALF_WIDTH: f64 = 16.0;
// Entries of the filter per input sample; what lies between is interpolated.
const PHASES: usize = 64;
// The share of the lower rate's band that passes untouched, leaving the filter room to fall off.
const PASSBAND: f64 = 0.92;

pub struct Resampler {
    // Input samples per output sample.
    step: f64,
    // One side of the symmetric filter, from its centre out.
    kernel: Vec<f32>,
    half: usize,
    // Input still under the filter, and where in it the next output sample is centred.
    held: Vec<[f32; 2]>,
    position: f64,
}

impl Resampler {
    pub fn new(from_hz: u32, to_hz: u32) -> Self {
        let step = f64::from(from_hz.max(1)) / f64::from(to_hz.max(1));
        let cutoff = PASSBAND * (1.0 / step).min(1.0);
        let half = (HALF_WIDTH * step.max(1.0)).ceil() as usize;
        let kernel = (0..=half * PHASES + 1).map(|i| filter(i as f64 / PHASES as f64, cutoff, half as f64) as f32).collect();
        Self { step, kernel, half, held: vec![[0.0; 2]; half * 2], position: half as f64 }
    }

    pub fn process(&mut self, stereo: &[f32]) -> Vec<f32> {
        if self.step == 1.0 {
            return stereo.to_vec();
        }
        self.held.extend_from_slice(stereo.as_chunks::<2>().0);
        let mut out = Vec::with_capacity((stereo.len() as f64 / self.step) as usize + 4);
        while self.position as usize + self.half < self.held.len() {
            out.extend_from_slice(&self.at(self.position));
            self.position += self.step;
        }
        let done = (self.position as usize).saturating_sub(self.half).min(self.held.len());
        self.held.drain(..done);
        self.position -= done as f64;
        out
    }

    fn at(&self, position: f64) -> [f32; 2] {
        let centre = position as usize;
        let first = (centre + 1).saturating_sub(self.half);
        let (mut sum, mut weight) = ([0.0f32; 2], 0.0f32);
        for (i, sample) in self.held[first..=centre + self.half].iter().enumerate() {
            let at = ((first + i) as f64 - position).abs() * PHASES as f64;
            let (index, between) = (at as usize, at.fract() as f32);
            let Some(&[near, far]) = self.kernel.get(index..index + 2).and_then(<[f32]>::first_chunk) else { continue };
            let w = near + (far - near) * between;
            sum = [sum[0] + sample[0] * w, sum[1] + sample[1] * w];
            weight += w;
        }
        // Dividing by the weights used keeps the level the same at every phase.
        sum.map(|s| s / weight)
    }
}

// A sinc at `cutoff` (of half the input rate) under a Blackman window `half` samples to a side.
fn filter(x: f64, cutoff: f64, half: f64) -> f64 {
    use std::f64::consts::PI;
    if x >= half {
        return 0.0;
    }
    let sinc = if x == 0.0 { 1.0 } else { (PI * cutoff * x).sin() / (PI * cutoff * x) };
    let window = 0.42 + 0.5 * (PI * x / half).cos() + 0.08 * (2.0 * PI * x / half).cos();
    cutoff * sinc * window
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, rate: u32) -> Vec<f32> {
        (0..rate).flat_map(|i| [0.5 * (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin(); 2]).collect()
    }

    // The level of `hz` in the left channel, in dB.
    fn level(stereo: &[f32], hz: f32, rate: u32) -> f32 {
        let left: Vec<f32> = stereo.iter().step_by(2).copied().collect();
        let n = left.len() as f32;
        let (re, im) = left.iter().enumerate().fold((0.0f32, 0.0f32), |(re, im), (i, s)| {
            let window = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n).cos();
            let angle = std::f32::consts::TAU * ((f64::from(hz) * i as f64 / f64::from(rate)).fract() as f32);
            (re + s * window * angle.cos(), im + s * window * angle.sin())
        });
        20.0 * (4.0 * re.hypot(im) / n).max(1e-9).log10()
    }

    fn convert(input: &[f32], from: u32, to: u32) -> Vec<f32> {
        let mut resampler = Resampler::new(from, to);
        input.chunks(960).flat_map(|chunk| resampler.process(chunk)).collect()
    }

    #[test]
    fn keeps_the_length_and_the_level() {
        for (from, to) in [(24_000, 48_000), (48_000, 16_000), (44_100, 48_000), (48_000, 48_000)] {
            let out = convert(&vec![0.5; from as usize * 2], from, to);
            assert!((out.len() as i64 / 2 - i64::from(to)).abs() <= 1, "{from} -> {to}: {}", out.len() / 2);
            assert!(out[out.len() / 2..].iter().all(|s| (s - 0.5).abs() < 1e-3), "{from} -> {to} keeps a constant");
        }
    }

    #[test]
    fn what_the_new_rate_cannot_carry_is_gone_and_the_voice_is_not() {
        // A tone past half the new rate, and where folding would put it.
        for (from, to, hz, folded) in [(48_000, 16_000, 10_000.0, 6_000.0), (48_000, 24_000, 14_000.0, 10_000.0), (16_000, 48_000, 6_000.0, 10_000.0), (44_100, 48_000, 12_000.0, 15_900.0)] {
            let artefact = level(&convert(&tone(hz, from), from, to), folded, to);
            assert!(artefact < -50.0, "{from} -> {to}: {artefact:.1} dB at {folded} Hz");
        }
        for (from, to) in [(48_000, 16_000), (16_000, 48_000), (44_100, 48_000)] {
            let kept = level(&convert(&tone(3_000.0, from), from, to), 3_000.0, to);
            assert!((kept + 6.0).abs() < 0.3, "{from} -> {to} keeps 3 kHz: {kept:.2} dB");
        }
    }
}
