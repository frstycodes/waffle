// The reindeer on the composer: it trots after the pointer, walks when close and runs when far, blinks,
// looks up at a pointer high in the window, fidgets now and then (shakes off snow, sniffs, looks back, bows to
// play), and lies down, then sleeps, once the pointer has been still a while.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sheet {
    Run,
    Walk,
    Poses,
    Play,
}

// Cells in reindeer-poses.png and reindeer-play.png.
const STAND: usize = 0;
const BLINK: usize = 1;
const LOOK_UP: usize = 2;
const LIE: usize = 3;
const SHAKE: [usize; 2] = [0, 1];
const BOW: usize = 2;
const SNIFF: usize = 3;
const LOOK_BACK: usize = 4;
const ASLEEP: usize = 5;

const RUN_ABOVE: f32 = 75.;
const TOP_SPEED: f32 = 115.;
// The longest stretch one step moves it: a step that comes late, or the first after a rest, doesn't throw it forward.
const MAX_STRIDE: f32 = 0.05;
// It sets off only once the pointer is this far away, so a twitch of the mouse doesn't start it.
const SET_OFF: f32 = 28.;
const LIE_AFTER: f32 = 12.;
const SLEEP_AFTER: f32 = 20.;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act {
    Shake,
    Sniff,
    LookBack,
    Bow,
}

pub struct Deer {
    pub x: f32,
    vx: f32,
    chasing: bool,
    pub face: f32,
    dist: f32,
    clock: f32,
    blink_at: f32,
    act: Option<(Act, f32)>,
    act_at: f32,
    mouse: (f32, f32),
    still: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pose {
    pub sheet: Sheet,
    pub cell: usize,
}

impl Deer {
    pub fn new(x: f32) -> Self {
        Self { x, vx: 0., chasing: false, face: 1., dist: 0., clock: 0., blink_at: 3., act: None, act_at: 6., mouse: (x, 0.), still: 0. }
    }

    // Moves toward the pointer within `span` (the pile's ends, less a body's width) for `dt` seconds.
    pub fn step(&mut self, dt: f32, mouse: (f32, f32), span: (f32, f32), rng: &mut Rng) {
        self.clock += dt;
        let moved = (mouse.0 - self.mouse.0).abs() + (mouse.1 - self.mouse.1).abs() > 1.;
        self.still = if moved { 0. } else { self.still + dt };
        self.mouse = mouse;
        let pointer = mouse.0.clamp(span.0, span.1.max(span.0));
        self.chasing |= (pointer - self.x).abs() > SET_OFF;
        let target = if self.chasing { pointer } else { self.x };
        let stride = dt.min(MAX_STRIDE);
        let ax = (target - self.x) * 3. - self.vx * 3.5;
        self.vx = (self.vx + ax * stride).clamp(-TOP_SPEED, TOP_SPEED);
        if (target - self.x).abs() < 3. && self.vx.abs() < 12. {
            self.vx = 0.;
            self.chasing = false;
        }
        self.x = (self.x + self.vx * stride).clamp(span.0, span.1.max(span.0));
        self.dist += (self.vx * stride).abs();
        if self.vx.abs() > 8. {
            self.face = self.vx.signum();
            self.act = None;
            self.act_at = self.clock + rng.range(4., 8.);
        }
        if self.act.is_some_and(|(_, until)| self.clock > until) {
            self.act = None;
        }
        if self.act.is_none() && self.clock > self.act_at && self.still < LIE_AFTER {
            let act = [Act::Shake, Act::Sniff, Act::LookBack, Act::Bow][(rng.next() * 4.) as usize % 4];
            self.act = Some((act, self.clock + if act == Act::Shake { 0.7 } else { 1.6 }));
            self.act_at = self.clock + rng.range(4., 8.);
        }
        if self.clock > self.blink_at + 0.14 {
            self.blink_at = self.clock + rng.range(2.5, 5.);
        }
    }

    // Whether what it shows changes from frame to frame: standing, lying and sleeping it mostly doesn't.
    pub fn moving(&self) -> bool {
        self.vx != 0. || self.chasing || matches!(self.act, Some((Act::Shake, _)))
    }

    // What it shows this frame; `feet_y` is where it stands, to tell a pointer well above it.
    pub fn pose(&self, feet_y: f32) -> Pose {
        let pose = |sheet, cell| Pose { sheet, cell };
        let speed = self.vx.abs();
        if speed > RUN_ABOVE {
            return pose(Sheet::Run, (self.dist / 11.) as usize % 6);
        }
        if speed > 8. {
            return pose(Sheet::Walk, (self.dist / 7.) as usize % 6);
        }
        if let Some((act, _)) = self.act {
            return match act {
                Act::Shake => pose(Sheet::Play, SHAKE[(self.clock / 0.09) as usize % 2]),
                Act::Sniff => pose(Sheet::Play, SNIFF),
                Act::LookBack => pose(Sheet::Play, LOOK_BACK),
                Act::Bow => pose(Sheet::Play, BOW),
            };
        }
        if self.still > SLEEP_AFTER {
            return pose(Sheet::Play, ASLEEP);
        }
        if self.still > LIE_AFTER {
            return pose(Sheet::Poses, LIE);
        }
        if self.clock > self.blink_at && self.clock < self.blink_at + 0.14 {
            return pose(Sheet::Poses, BLINK);
        }
        if self.mouse.1 < feet_y - 220. {
            return pose(Sheet::Poses, LOOK_UP);
        }
        pose(Sheet::Poses, STAND)
    }
}

// A tiny xorshift: a reindeer's fidgets need no better, and no dependency.
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }

    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32
    }

    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_near_runs_far_then_rests_and_sleeps() {
        let mut rng = Rng::new(7);
        let mut deer = Deer::new(100.);
        deer.step(0.016, (110., 500.), (0., 1000.), &mut rng);
        deer.step(0.016, (900., 500.), (0., 1000.), &mut rng);
        for _ in 0..20 {
            deer.step(0.016, (900., 500.), (0., 1000.), &mut rng);
        }
        assert_eq!(deer.pose(500.).sheet, Sheet::Run, "far away, it runs");
        assert!(deer.vx.abs() <= TOP_SPEED, "it never races");
        for _ in 0..(30. / 0.016) as usize {
            deer.step(0.016, (900., 500.), (0., 1000.), &mut rng);
        }
        assert!((deer.x - 900.).abs() < 4., "it arrives");
        let rest = deer.pose(500.);
        assert_eq!((rest.sheet, rest.cell), (Sheet::Play, ASLEEP), "a still pointer puts it to sleep");
        assert!(!deer.moving(), "asleep, it needs no frames");
        let at = deer.x;
        deer.step(0.1, (300., 500.), (0., 1000.), &mut rng);
        assert!(deer.moving() && (deer.x - at).abs() < 6., "woken by a late step, it sets off without a jump: {at} to {}", deer.x);
    }
}
