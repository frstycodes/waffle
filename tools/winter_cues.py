# Waffle winter, the Christmas sound pack: renders every cue but push-to-talk into assets/sounds/christmas/.
#   SOUNDFONT=path/to/MuseScore_General.sf3 python3 tools/winter_cues.py [cue...]
# Sampled instruments play the notes (fluidsynth and a General MIDI soundfont; MuseScore_General is MIT, its notice is
# in assets/sounds/christmas/SOUNDFONT_LICENSE.md); fairy dust (a cloud of tiny high chimes) and air (a breath of
# filtered noise) are synthesised on top, far under the notes. Both rings open as Waffle's normal ring; the incoming
# one then steps up instead of down, a layer joining every bar or two, until it arrives.
import math, os, random, struct, subprocess, sys, tempfile, wave

import sound_cues as c

EPIANO, CELESTA, GLOCK, MUSICBOX, VIBES, TUBULAR, BASS, PIZZ, HARP, STRINGS, OOHS, HORN = 4, 8, 9, 10, 11, 14, 32, 45, 46, 48, 53, 60
JINGLE, TRIANGLE = 83, 81   # General MIDI percussion keys
V, EP, CEL, GLK, BAS, STR, HRN, OOH, PZ, PERC, MBX, TUB, HRP = range(13)   # channels; 9 is percussion
MAR = 13
# Push-to-talk fires many times a minute, so it keeps the plain sound.
PLAIN = {"ptt_start", "ptt_stop"}
TICKS = 960     # MIDI ticks a second: 480 a beat at the 120 bpm a file without a tempo plays at
ROOM = {"room-size": 0.75, "damp": 0.5, "width": 30, "level": 0.45}
# Where each instrument sits, left (0) to right (127): a centred mix sounds narrow next to a room.
PANS = {V: 44, EP: 84, CEL: 30, GLK: 100, MBX: 96, HRP: 28, PZ: 98, MAR: 76, STR: 50, HRN: 80, OOH: 44, TUB: 34}
PROGRAMS = {MAR: 12, V: VIBES, EP: EPIANO, CEL: CELESTA, GLK: GLOCK, BAS: BASS, STR: STRINGS, HRN: HORN, OOH: OOHS, PZ: PIZZ, MBX: MUSICBOX, TUB: TUBULAR, HRP: HARP}
# A plain celesta stings above 2.5 kHz, so everything
# sampled is shelved down there, the short cues hardest; dust and air are added after, at their own level.
CUE_SHELF, RING_SHELF = -16, -8
DUST = 0.0011   # one grain of dust against a full-scale note
AIR = 0.0055    # the air's peak against a full-scale note
RING = 4.0      # seconds a struck note is left to ring: no note-off inside a cue, so nothing stops short

STEP = c.RINGING_STEP
BAR = 8 * STEP
# One bar each: the figure's top, low and middle notes (played top low mid top low [mid], as the normal ring does),
# the bass, the chord under it, and how hard it is played.
RING_BARS = [
    ("D5", "C4", "G4", "C3", "C4 E4 G4", 0.66),
    ("D5", "C4", "G4", "C3", "C4 E4 G4", 0.66),
    ("E5", "C4", "G4", "A2", "C4 E4 G4", 0.72),
    ("E5", "C4", "G4", "A2", "C4 E4 G4", 0.76),
    ("F5", "C4", "A4", "F2", "C4 F4 A4", 0.82),
    ("F5", "C4", "A4", "F2", "C4 F4 A4", 0.86),
    ("G5", "D4", "B4", "G2", "D4 G4 B4", 0.92),
    ("G#5", "D4", "B4", "E2", "D4 E4 G#4", 0.97),
    ("A5", "C5", "F5", "F2", "C4 F4 A4", 1.03),
    ("B5", "D5", "G5", "G2", "D4 G4 B4", 1.09),
    ("C6", "E5", "G5", "C2", "E4 G4 C5", 1.15),
]
SETTLE = "C4 G4 D5 E5"      # the last bar: one rolled chord, and the normal ring's first notes as a pickup into the loop
GRAND = 8                   # the bar (from 0) the full ensemble is in by
SWELL = [(2, 22), (GRAND, 86), (11, 118), (12, 2)]     # expression of the held instruments, as (bar, value)

# The short cues. Each family has its own instrument, shape and length, and its own place for the jingle, the dust
# and the air, so no two are mistaken for each other; a pair (mute/unmute, join/leave) mirrors itself.
# voices: (channel, transpose, velocity). jingles and tings: (seconds, velocity). dust: (start, seconds, level, drift),
# drift +1 rising in pitch, -1 falling. air: (start, rise, fall, level). extras: (seconds, channel, note, velocity).
def a_cue(voices, notes, onsets, tail, jingles=(), tings=(), dust=None, air=None, extras=()):
    return dict(voices=voices, notes=notes.split(), onsets=onsets, tail=tail, jingles=jingles, tings=tings, dust=dust, air=air, extras=extras)


CUES = {
    # Controls are hollow fifths on a marimba (a quick, dry strike), people are octaves on bells: two different
    # sounds, so undeafening can't be taken for someone arriving.
    # The mic: two fifths, mid-register. Muting steps down onto a puff of air; unmuting steps up into a glint.
    "mute":     a_cue([(MAR, 0, 60), (EP, 0, 58)], "G4+D5 C4+G4", [0, 0.09], 1.1, jingles=[(0, 20)], air=(0, 0.03, 0.25, 0.6), extras=[(0.09, BAS, "C3", 40)]),
    "unmute":   a_cue([(MAR, 0, 62), (V, 0, 48), (EP, -12, 46)], "C4+G4 G4+D5", [0, 0.08], 1.5, jingles=[(0.08, 28)], dust=(0.12, 0.5, 0.6, 1)),
    # Sound: four fifths across two octaves. Deafening sinks onto a bass note as the air breathes out;
    # undeafening starts from that bass note and climbs out as it breathes in.
    "deafen":   a_cue([(MAR, 0, 60), (V, 0, 46), (EP, -12, 54)], "G4+D5 C4+G4 G3+D4 C3+G3", [0, 0.1, 0.19, 0.29], 1.8, jingles=[(0, 20)],
                      air=(0, 0.05, 0.9, 1.2), extras=[(0.29, BAS, "C2", 58)]),
    "undeafen": a_cue([(MAR, 0, 60), (V, 0, 46), (EP, -12, 54)], "C3+G3 G3+D4 C4+G4 G4+D5", [0, 0.08, 0.16, 0.24], 1.9, jingles=[(0.24, 28)],
                      dust=(0.28, 0.6, 0.6, 1), air=(0, 0.3, 0.4, 1.1), extras=[(0, BAS, "C2", 58)]),
    # People: two notes in octaves. Arriving leaps up a fourth on a celesta and the sleigh bells shake twice;
    # leaving drops a sixth on a music box, its one jingle first and the dust drifting down.
    "user_join":  a_cue([(CEL, 0, 66), (MBX, 0, 42), (EP, 0, 44)], "G4+G5 C5+C6", [0, 0.1], 1.9, jingles=[(0.1, 40), (0.27, 26)],
                        dust=(0.14, 0.8, 0.8, 1), air=(0, 0.1, 0.5, 0.7)),
    "user_leave": a_cue([(MBX, 0, 60), (CEL, 0, 40), (EP, -12, 52)], "C5+C6 E4+E5", [0, 0.11], 1.9, jingles=[(0, 34)], dust=(0.05, 0.6, 0.5, -1)),
    # Moved: a quick flick on a harp, over almost before it starts.
    "user_moved": a_cue([(HRP, 0, 64), (MAR, 0, 50)], "C5 G4 E5", [0, 0.055, 0.11], 1.5, tings=[(0.11, 24)], dust=(0.13, 0.4, 0.5, 0)),
    # Hanging up: three low octaves on a vibraphone and a bell, the last turned minor over a bass note; only air after.
    "disconnect": a_cue([(V, 0, 60), (EP, 0, 54), (TUB, 0, 36)], "E4+E5 C4+C5 G#3+G#4", [0, 0.12, 0.25], 2.1,
                        air=(0.2, 0.2, 1.0, 1.0), extras=[(0.25, BAS, "F2", 56)]),
    # A stream: a harp. Starting sweeps up into three shakes of the bells; ending rolls back down.
    "stream_started": a_cue([(HRP, 0, 60), (V, 0, 60), (CEL, 12, 30)], "C4 E4 G4 D5 E5 G5", [0, 0.06, 0.12, 0.18, 0.24, 0.32], 2.0,
                            jingles=[(0.32, 44), (0.48, 34), (0.64, 24)], dust=(0.34, 1.0, 0.9, 1), air=(0, 0.3, 0.6, 0.9)),
    "stream_ended":   a_cue([(HRP, 0, 58), (EP, -12, 48)], "G5 E5 C5 G4 C4", [0, 0.07, 0.14, 0.21, 0.3], 1.9, dust=(0.05, 0.5, 0.4, -1), air=(0.2, 0.1, 0.8, 0.8)),
    # Viewers: plucked strings, drier and smaller than people joining a call.
    "stream_user_joined": a_cue([(PZ, 0, 66), (GLK, 0, 28)], "E4 G4 D5", [0, 0.1, 0.2], 1.5, tings=[(0.2, 20)], dust=(0.22, 0.4, 0.5, 1)),
    "stream_user_left":   a_cue([(PZ, 0, 64), (EP, -12, 44)], "D5 G4 E4", [0, 0.1, 0.2], 1.4),
    # Messages: a music box plink, the quietest thing here. A mention knocks twice and steps up, with a triangle.
    "message": a_cue([(MBX, 0, 62), (EP, -12, 40)], "E5 G5", [0, 0.1], 1.3, dust=(0.1, 0.35, 0.4, 0)),
    "mention": a_cue([(GLK, 0, 34), (V, 0, 64), (EP, -12, 46)], "G5 G5 C6", [0, 0.12, 0.24], 1.6, tings=[(0, 20)], jingles=[(0.24, 30)], dust=(0.26, 0.5, 0.6, 1)),
    # Activities: a marimba with a swung rhythm over a bass note; its people are two marimba notes.
    "activity_launch":    a_cue([(MAR, 0, 70), (EP, -12, 50)], "C4 G4 C5 E5", [0, 0.12, 0.18, 0.3], 1.9, jingles=[(0.3, 40), (0.42, 30)],
                                dust=(0.32, 0.7, 0.7, 1), extras=[(0, BAS, "C2", 56)]),
    "activity_end":       a_cue([(MAR, 0, 66), (EP, -12, 48)], "E5 C5 G4 C4", [0, 0.12, 0.18, 0.3], 1.8, air=(0.2, 0.1, 0.7, 0.8), extras=[(0.3, BAS, "C2", 50)]),
    "activity_user_join": a_cue([(MAR, 0, 66), (CEL, 12, 28)], "G4 E5", [0, 0.1], 1.4, tings=[(0.1, 26)], dust=(0.12, 0.4, 0.5, 1)),
    "activity_user_left": a_cue([(MAR, 0, 62)], "E5 G4", [0, 0.1], 1.3),
}
CUE_FADE = 1.1      # a cue fades over this long, or its second half if that is shorter
# A cue is a strike and an afterglow: 12 dB down within 0.3-0.5 s of the peak, 24 dB by about a second,
# and only room and shimmer after. A sampled mallet left alone stays within 6 dB for a full second, which reads as
# long and loud. So a tenth of a second after its last note a cue falls away to an afterglow, smoothly.
FALL_AFTER, FALL, AFTERGLOW = 0.1, 0.13, 0.07    # seconds, time constant, the level it falls to
# How much of the listener a cue asks for, as its energy in dB: what is
# aimed at you is loudest, what you did yourself is a quiet confirmation, what others do around you is quietest.
ATTENTION = {
    "mention": -22.5, "disconnect": -23,
    "message": -24.5, "user_moved": -24.5, "user_join": -25, "user_leave": -25, "stream_started": -25, "activity_launch": -25,
    "mute": -27, "unmute": -27, "deafen": -27, "undeafen": -27, "stream_ended": -27.5, "activity_end": -27.5,
    "stream_user_joined": -29, "stream_user_left": -29, "activity_user_join": -29, "activity_user_left": -29,
}


# Where the normal ring's notes fall inside its odd and even bars: steps 1-5 (a held low fifth on step 6), then 1-6.
def normal_figure():
    return [n * STEP for n in range(1, 6)], [n * STEP for n in range(1, 7)]


# Events are (seconds, seconds long, channel, key, velocity). A piece is (events, controllers, dust, air, period).
def ringing(rng):
    events, controllers, dust, air = [], [], [], []
    figure = normal_figure()

    def hit(at, length, channel, key, velocity, human=True):
        late, touch = (rng.uniform(-0.005, 0.007), rng.randint(-4, 4)) if human else (0, 0)
        events.append((max(0, at + late), length, channel, key, max(1, min(127, round(velocity) + touch))))

    for b, (top, low, mid, bass, chord, shape) in enumerate(RING_BARS):
        start, offsets, chord = b * BAR, figure[b % 2], [pitch(note) for note in chord.split()]
        for offset, note in zip(offsets, (top, low, mid, top, low, mid)):
            at, key, leads = start + offset, pitch(note), note == top
            # The normal ring, octave-doubled as it is, on a vibraphone with an electric piano under it.
            hit(at, RING, V, key, (70 if leads else 62) * shape)
            hit(at, RING, V, key + 12, (58 if leads else 50) * shape)
            hit(at, 1.2, EP, key, 50 * shape)
            # From the first step up, a celesta glints on the top note; from the grand bars a glockenspiel too.
            if leads and b >= 2:
                hit(at, RING, CEL, key + 12, 20 + 3.5 * b)
            if leads and b >= GRAND:
                hit(at, RING, GLK, key + 12, 30)
        # The normal ring's held low C, then a bass that walks under the rise.
        hit(start, BAR, EP if b < 2 else BAS, pitch(bass), 54 if b < 2 else 70 * shape, False)
        if b % 2 == 0:
            hit(start + 6 * STEP, 2 * STEP, EP if b < 2 else BAS, pitch(bass) + (-5 if b < 2 else 7), 46 if b < 2 else 56 * shape, False)
        if b >= 2:
            for key in chord:
                hit(start, BAR, STR, key, 58, False)
        if 4 <= b < GRAND:
            for beat in (2, 6):
                hit(start + beat * STEP, 0.3, PZ, chord[1], 46 * shape)
                hit(start + beat * STEP, 0.3, PZ, chord[2], 46 * shape)
        if b >= 6:
            hit(start, BAR, HRN, pitch(bass) + 12, 50, False)
            hit(start, BAR, HRN, pitch(bass) + 19, 46, False)
        if b >= GRAND:
            hit(start, BAR, OOH, chord[1] + 12, 46, False)
            hit(start, BAR, OOH, chord[2] + 12, 46, False)
        if b in (GRAND, 10):
            hit(start, 5, TUB, pitch(bass) % 12 + 60, 44, False)
        # A triangle keeps time through the first step up; sleigh bells come in under the next and grow.
        if b in (2, 3):
            for beat in (0, 4):
                hit(start + beat * STEP, 0.2, PERC, TRIANGLE, 16 + 2 * b)
        if b >= 4:
            for beat in (0, 2, 4, 6):
                hit(start + beat * STEP, 0.2, PERC, JINGLE, 16 + 6 * (b - 4))
            if b >= 6:
                for beat in (3, 7):
                    hit(start + beat * STEP, 0.2, PERC, JINGLE, 6 * (b - 4))
        if b % 2 and b < GRAND:
            dust.append((start + offsets[-1] + 0.1, 0.8, 0.3 + 0.1 * b))
    # A harp swept up the scale into each of the two arrivals.
    for arrival, scale, loudest in ((GRAND, "G3 A3 B3 C4 D4 E4 F4 G4 A4 C5 E5 F5", 60), (10, "G3 B3 D4 F4 G4 B4 D5 F5 G5 B5", 66)):
        notes = scale.split()
        for n, note in enumerate(notes):
            hit(arrival * BAR - 0.5 * (1 - n / len(notes)), 0.8, HRP, pitch(note), loudest - 30 + 30 * n / len(notes), False)
    # The last bar settles: one rolled chord, the bells thinning, the normal ring's first notes on a music box.
    start = 11 * BAR
    for n, note in enumerate(SETTLE.split()):
        hit(start + n * 0.03, RING, V, pitch(note), 60)
        hit(start + n * 0.03, 1.6, EP, pitch(note), 44)
        hit(start, BAR, STR, pitch(note), 58, False)
    hit(start, BAR, BAS, pitch("C2"), 66, False)
    hit(start, BAR, HRN, pitch("C3"), 50, False)
    hit(start, BAR, OOH, pitch("G4"), 46, False)
    for beat, velocity in ((0, 40), (2, 28), (4, 16)):
        hit(start + beat * STEP, 0.2, PERC, JINGLE, velocity)
    for offset, note in zip(figure[1][3:], ("D6", "C5", "G5")):
        hit(start + offset, RING, MBX, pitch(note), 38)
    for channel in (STR, HRN, OOH):
        for (a, low), (b, high) in zip(SWELL, SWELL[1:]):
            steps = (b - a) * 16
            controllers += [((a + (b - a) * n / steps) * BAR, channel, 11, round(low + (high - low) * n / steps)) for n in range(steps + 1)]
    dust += [(GRAND * BAR, 1.2, 1.0), (9 * BAR, 1.2, 1.0), (10 * BAR, 2.6, 1.2)]
    air += [(2 * BAR, 2 * BAR, 3.0, 0.4), (7 * BAR, BAR, 0.6, 1.1), (9.5 * BAR, 0.5 * BAR, 1.4, 1.0)]
    return events, controllers, dust, air, 12 * BAR


def cue(name, rng):
    q = CUES[name]
    events = []
    for channel, transpose, velocity in q["voices"]:
        for i, chord in enumerate(q["notes"]):
            # A phrase grows into its last note.
            events += [(q["onsets"][i], RING, channel, pitch(note) + transpose, velocity - 10 + round(10 * i / max(1, len(q["notes"]) - 1))) for note in chord.split("+")]
    events += [(at, 0.2, PERC, JINGLE, velocity) for at, velocity in q["jingles"]]
    events += [(at, 0.2, PERC, TRIANGLE, velocity) for at, velocity in q["tings"]]
    events += [(at, RING, channel, pitch(note), velocity) for at, channel, note, velocity in q["extras"]]
    return events, [], [q["dust"]] if q["dust"] else [], [q["air"]] if q["air"] else []


# Fairy dust: dozens of tiny chimes (4.5-12 kHz sines, a soft attack, a third of a second's ring) falling thickest at
# first and thinning out, scattered left to right.
def add_dust(out, wraps, start, length, level, rng, drift=0):
    for _ in range(int(45 * length)):
        along = rng.random() ** 1.6
        height = rng.random() if not drift else 0.25 * rng.random() + 0.75 * (along if drift > 0 else 1 - along)
        f, ring, pan = 4500 * (12000 / 4500) ** height, rng.uniform(0.2, 0.5), rng.random()
        loud = DUST * level * rng.uniform(0.3, 1) * (1 - 0.6 * along)
        first = int((start + length * along) * c.RATE)
        for n in range(int(ring * 4 * c.RATE)):
            at = first + n
            if at >= len(out):
                if not wraps:
                    break
                at %= len(out)
            v = loud * min(1, n / (0.04 * c.RATE)) * math.exp(-n / (ring * c.RATE)) * math.sin(2 * math.pi * f * n / c.RATE)
            out[at][0] += v * (1 - pan)
            out[at][1] += v * pan


# Air: noise between about 2 and 8 kHz that breathes in over `rise` seconds and out over `fall`, different in each ear.
def add_air(out, wraps, start, rise, fall, level, rng):
    first = int(start * c.RATE)
    for side in (0, 1):
        low = high = previous = 0.0
        for n in range(int((rise + fall * 5) * c.RATE)):
            at = first + n
            if at >= len(out):
                if not wraps:
                    break
                at %= len(out)
            white = rng.uniform(-1, 1)
            low += 0.65 * (white - low)                 # one-pole lowpass near 8 kHz
            high = 0.77 * (high + low - previous)       # one-pole highpass near 2 kHz
            previous = low
            t = n / c.RATE
            out[at][side] += AIR * level * min(1, t / rise) * math.exp(-max(0, t - rise) / fall) * high


def play(events, controllers, dust, air, peak, period, length, shelf, rng, tmp, falls=(), energy=None):
    midi = [(0, bytes([0xC0 | channel, program])) for channel, program in PROGRAMS.items()]
    midi += [(0, bytes([0xB0 | channel, 10, pan])) for channel, pan in PANS.items()]
    midi += [(at, bytes([0xB0 | channel, number, value])) for at, channel, number, value in controllers]
    for at, ring, channel, key, velocity in events:
        midi += [(at, bytes([0x90 | channel, key, velocity])), (at + ring, bytes([0x80 | channel, key, 0]))]
    midi.append((max(at + ring for at, ring, *_ in events) + 2.5, b"\xff\x2f\x00"))
    track, at = b"", 0
    # Note-offs sort ahead of note-ons at the same tick, so a repeated note restrikes.
    for when, event in sorted(midi, key=lambda e: (round(e[0] * TICKS), e[1][0] & 0xF0 == 0x90)):
        tick = round(when * TICKS)
        track, at = track + varlen(tick - at) + event, tick
    path = os.path.join(tmp, "cue")
    with open(path + ".mid", "wb") as f:
        f.write(b"MThd" + struct.pack(">IHHH", 6, 0, 1, 480) + b"MTrk" + struct.pack(">I", len(track)) + track)
    room = [arg for name, value in ROOM.items() for arg in ("-o", f"synth.reverb.{name}={value}")]
    subprocess.run(["fluidsynth", "-ni", "-q", "-r", str(c.RATE), "-g", "0.35", *room, "-F", path + ".raw.wav", os.environ["SOUNDFONT"], path + ".mid"], check=True, stdout=subprocess.DEVNULL)
    subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-i", path + ".raw.wav", "-af", f"highshelf=f=2500:g={shelf},lowpass=f=10000", path + ".wav"], check=True)
    with wave.open(path + ".wav") as w:
        pairs = [(l / 32768, r / 32768) for l, r in struct.iter_unpack("<hh", w.readframes(w.getnframes()))]
    # A loop: what rings past the period is laid over its start, so the room carries across the seam.
    size = int((period or length) * c.RATE)
    out = [list(pair) for pair in (pairs + [(0.0, 0.0)] * size)[:size]]
    if period:
        for n, (l, r) in enumerate(pairs[size:2 * size]):
            out[n][0] += l
            out[n][1] += r
    for start, end in falls:
        for n in range(int(start * c.RATE), min(size, int(end * c.RATE))):
            gain = AFTERGLOW + (1 - AFTERGLOW) * math.exp(-(n / c.RATE - start) / FALL)
            out[n][0] *= gain
            out[n][1] *= gain
    top = max(max(abs(l), abs(r)) for l, r in out)
    if energy is not None:
        now = 10 * math.log10(sum(((l + r) / 2) ** 2 for l, r in out) / c.RATE)
        peak = min(peak, top * 10 ** ((energy - now) / 20))
    out = [[l * peak / top, r * peak / top] for l, r in out]
    for start, span, level, *drift in dust:
        add_dust(out, bool(period), start, span, level * peak / 0.45, rng, *drift)
    for start, rise, fall, level in air:
        add_air(out, bool(period), start, rise, fall, level * peak / 0.45, rng)
    if not period:
        # Everything is still ringing at the end of a cue, so the whole of it fades together.
        fade = int(min(CUE_FADE, length / 2) * c.RATE)
        for n in range(fade):
            gain = 0.5 + 0.5 * math.cos(math.pi * n / fade)
            out[size - fade + n][0] *= gain
            out[size - fade + n][1] *= gain
    return [tuple(pair) for pair in out]


# The normal outgoing ring's two periods, each phrase falling away after `build` says it ends.
def phrases(build):
    period = c.LOOPS["call_calling"]
    events, dust, air, falls = [], [], [], []
    for phrase in (0, 1):
        start = phrase * period
        end = build(phrase, lambda at, ring, channel, note, velocity: events.append((start + at, ring, channel, pitch(note) if isinstance(note, str) else note, velocity)),
                    lambda at, span, level, drift=0: dust.append((start + at, span, level, drift)), lambda *a: air.append((start + a[0], *a[1:])))
        falls.append((start + end, start + period))
    return events, [], dust, air, 2 * period, falls


# Outgoing: the normal outgoing ring at a trot, on a vibraphone over an electric piano, a sleigh bell on every note,
# and a flick off the end on harp and celesta, landing higher the second time.
def calling(rng):
    notes, onsets = c.CUES["call_calling"][:2]

    def build(phrase, hit, dust, air):
        for i, (chord, onset) in enumerate(zip(notes, onsets)):
            for n, note in enumerate(chord.split("+")):
                hit(onset, RING, V, note, 64)
                if n == 0:
                    hit(onset, 1.4, EP, note, 50)
            hit(onset, 0.2, PERC, JINGLE, 34 if i % 3 == 0 else 20)
        hit(0, 1.2, BAS, "C2", 54)
        hit(0.68, 1.2, BAS, "G2", 50)
        for at, note in ((1.15, "G5"), (1.22, "E6" if phrase else "C6")):
            hit(at, RING, HRP, pitch(note) - 12, 52)
            hit(at, RING, CEL, note, 44)
        air(0, 0.15, 0.6, 0.8)
        dust(1.24, 0.6, 0.8, 1)
        return 1.22 + 0.3
    return phrases(build)


def pitch(note):
    return c.NAMES[note[:-1]] + 12 * (int(note[-1]) + 1)


# A MIDI variable-length quantity: seven bits a byte, the top bit set on all but the last.
def varlen(n):
    out = [n & 0x7f]
    while n := n >> 7:
        out.insert(0, n & 0x7f | 0x80)
    return bytes(out)


def main():
    assert set(ATTENTION) == set(CUES), "every cue has an attention level"
    assert c.RINGING_ONSETS[1:7] == [*normal_figure()[0], 6 * STEP], "the normal ring moved: re-derive the figure"
    only = set(sys.argv[1:])
    root = os.path.join(os.path.dirname(__file__), "..", "assets", "sounds", "christmas")
    os.makedirs(root, exist_ok=True)
    for name, spec in c.CUES.items():
        if name in PLAIN or (only and name not in only):
            continue
        rng, peak = random.Random(name), spec[4]
        with tempfile.TemporaryDirectory() as tmp:
            if name == "call_ringing":
                *piece, period = ringing(rng)
                samples = play(*piece, peak, period, None, RING_SHELF, rng, tmp)
            elif name == "call_calling":
                *piece, period, falls = calling(rng)
                samples = play(*piece, peak, period, None, RING_SHELF, rng, tmp, falls)
            else:
                last = CUES[name]["onsets"][-1]
                length = last + CUES[name]["tail"]
                samples = play(*cue(name, rng), peak, None, length, CUE_SHELF, rng, tmp, [(last + FALL_AFTER, length)], ATTENTION[name])
            with wave.open(os.path.join(tmp, "out.wav"), "wb") as w:
                w.setnchannels(2)
                w.setsampwidth(2)
                w.setframerate(c.RATE)
                w.writeframes(b"".join(struct.pack("<hh", int(l * 32767), int(r * 32767)) for l, r in samples))
            subprocess.run(["lame", "--quiet", "-V", "2", os.path.join(tmp, "out.wav"), os.path.join(root, name + ".mp3")], check=True)
        print(f"{name}: {len(samples) / c.RATE:.2f}s")


if __name__ == "__main__":
    main()
