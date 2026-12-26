"""Waffle's first launch and setup sounds, arranged and mixed from recordings.

Instruments: VSCO 2 Community Edition and VCSL (Versilian Studios, CC0). Dog, ball and collar: Freesound 192236, 630648,
461524, 754316, 827435, 788264, 533410, 531774 (all CC0). The beats are intro.js's: nothing here may move without the picture.

    python score.py <takes.json> <raw folder> <foley folder> <steps.json> <out folder>
"""
import json, os, re, subprocess, sys
import numpy as np

TAKES, RAW, FOLEY, STEPS, OUT = sys.argv[1:6]
SR, B, LENGTH = 48000, .45, 25 * .45 + .75
NOTE = dict(C=0, D=2, E=4, F=5, G=7, A=9, B=11)
def midi(n): return n if isinstance(n, (int, float)) else NOTE[n[0]] + n.count("#") - n[1:].count("b") + 12 * (int(n[-1]) + 1)
def db(v): return 10 ** (v / 20)

# folder, octave the library's names are off by, seat (-1 left .. 1 right), how far back it sits, level
BAND = dict(
    violins=("Violin_Section/Pizz", 12, -.32, .30, 0), violas=("Viola_Section/pizz", 12, -.12, .34, 0), cellos=("Cello_Section/pizzT", 12, .38, .32, 0),
    bass=("Solo_Contrabass/Pizz", 12, .16, .20, 0), bassoon=("Bassoon/stac", 12, .12, .30, 0), marimba=("Struck_Idiophones/Marimba", 12, .26, .26, 0),
    harp=("Strings/Harp", 0, -.48, .34, 0), violins_bow=("Violin_Section/Spic", 12, -.34, .34, 0), violas_bow=("Viola_Section/spic", 12, -.1, .36, 0),
    cellos_bow=("Cello_Section/spic", 12, .4, .34, 0), violins_long=("Violin_Section/susVib", 12, -.36, .42, 0), violas_long=("Viola_Section/susvib", 12, -.05, .44, 0),
    cellos_long=("Cello_Section/susvib", 12, .42, .42, 0), horn=("F_Horn/sus", 12, -.25, .62, 0))
takes = json.load(open(TAKES)); by = {}
for t in takes:
    # The bass's own low G rings a third of a semitone flat on its second partial; its F sharp stands in.
    if "Pizz_G0" not in t["p"]: by.setdefault(os.path.dirname(t["p"]), []).append(t)
cache = {}
def raw(p):
    if p not in cache: cache[p] = np.load(os.path.join(RAW, p.replace("/", "__")[:-4] + ".npy")).astype(np.float64)
    return cache[p]

tuned = {}
def pitch(x, key):
    """How many cents the take is off its key, by its strongest partials while it is being heard. Plucked notes sag as they ring."""
    if x["p"] not in tuned:
        a = raw(x["p"])[x["on"] + int(.04 * SR):x["on"] + int(.6 * SR)].mean(1); n = 1 << 18; X = np.abs(np.fft.rfft(a * np.hanning(len(a)), n)); f = 440 * 2 ** ((key - 69) / 12); got = []
        for h in range(1, 7): i, j = int(f * h * 2 ** (-.9 / 12) * n / SR), int(f * h * 2 ** (.9 / 12) * n / SR) + 2; k = i + int(X[i:j].argmax()); got.append((X[k], 1200 * np.log2(k * SR / n / (f * h))))
        got.sort(key=lambda g: g[1]); w = np.cumsum([g[0] for g in got]); tuned[x["p"]] = got[int(np.searchsorted(w, w[-1] / 2))][1]
    return tuned[x["p"]]

SINC, PHASES = 24, 512
_k = np.arange(-SINC // 2 + 1, SINC // 2 + 1)
_tab = np.array([np.sinc(_k - f) * np.kaiser(SINC * 64 + 1, 9)[np.clip(((_k - f) / SINC + .5) * SINC * 64, 0, SINC * 64).astype(int)] for f in np.arange(PHASES + 1) / PHASES])
def varispeed(x, ratio):
    if abs(ratio - 1) < 1e-5: return x
    n = int((len(x) - SINC) / ratio); at = np.arange(n) * ratio + SINC // 2; i = at.astype(int); h = _tab[((at - i) * PHASES).round().astype(int)]; o = np.zeros((n, 2))
    for j, k in enumerate(_k): o += x[np.clip(i + k, 0, len(x) - 1)] * h[:, j:j + 1]
    return o
def shape(x, lo=None, hi=None, order=2):
    """Cuts below lo and above hi, by a smooth curve on the spectrum."""
    n = 1 << int(np.ceil(np.log2(len(x) + 4800))); X = np.fft.rfft(x, n, axis=0); f = np.fft.rfftfreq(n, 1 / SR) + 1e-6; g = np.ones_like(f)
    if lo: g = g / np.sqrt(1 + (lo / f) ** (2 * order))
    if hi: g = g / np.sqrt(1 + (f / hi) ** (2 * order))
    return np.fft.irfft(X * g[:, None], n, axis=0)[:len(x)]
def shelf(x, f0, gain):
    n = 1 << int(np.ceil(np.log2(len(x) + 4800))); f = np.fft.rfftfreq(n, 1 / SR) + 1e-6; k = 1 / (1 + (f0 / f) ** 2); return np.fft.irfft(np.fft.rfft(x, n, axis=0) * (1 + (db(gain) - 1) * k)[:, None], n, axis=0)[:len(x)]

def bell(x, f0, wide):
    n = 1 << int(np.ceil(np.log2(len(x) + 4800))); f = np.fft.rfftfreq(n, 1 / SR) + 1e-6; return np.fft.irfft(np.fft.rfft(x, n, axis=0) * np.exp(-(np.log2(f / f0) / wide) ** 2 / 2)[:, None], n, axis=0)[:len(x)]

def room(seconds, seed=11, dark=5200):
    """A wooden hall: a few early walls, then a tail that loses its top first."""
    r = np.random.default_rng(seed); n = int(seconds * 1.25 * SR); t = np.arange(n) / SR; o = np.zeros((n, 2)); f = np.fft.rfftfreq(n, 1 / SR)
    for lo, hi, k in ((90, 350, 1.08), (350, 1200, 1), (1200, 3200, .74), (3200, dark, .48), (dark, 11000, .3)):
        X = np.fft.rfft(r.standard_normal((n, 2)), axis=0); g = 1 / (1 + (lo / np.maximum(f, 1)) ** 6) / (1 + (f / hi) ** 6); band = np.fft.irfft(X * g[:, None], n, axis=0); band /= np.sqrt((band ** 2).mean()); o += band * 10 ** (-3 * t / (seconds * k))[:, None] * (.9 if lo < 3000 else .55)
    o *= (1 - np.exp(-t / .018))[:, None] * .5
    for ms, g, side in ((11, .9, -.6), (17, .8, .7), (23, .62, -.2), (31, .55, .45), (41, .42, -.8), (53, .34, .6)): i = int(ms / 1000 * SR); o[i:i + 40] += g * np.hanning(40)[:, None] * np.array([1 - side, 1 + side]) * .8
    return o / np.sqrt((o ** 2).sum(0).mean())

class Desk:
    def __init__(s, length, seconds=1.5, seed=3):
        s.n = int(length * SR); s.dry = np.zeros((s.n, 2)); s.low = np.zeros((s.n, 2)); s.deep = False; s.send = np.zeros((s.n, 2)); s.r = np.random.default_rng(seed); s.turn = {}; s.ir = room(seconds); s.hush = None; s.damp = {}; s.ride = None
    def put(s, x, t, gain, pan, back):
        i = int(round(t * SR)); 
        if i < 0: x, i = x[-i:], 0
        x = x[:max(0, s.n - i)]; m, d = x.mean(1), (x[:, 0] - x[:, 1]) * .35; a = (np.clip(pan, -1, 1) + 1) * np.pi / 4; y = np.stack([m * np.cos(a) * 1.414 + d, m * np.sin(a) * 1.414 - d], 1) * gain
        (s.low if s.deep else s.dry)[i:i + len(y)] += y * (1 - back * .3); s.send[i:i + len(y)] += y * back * (.4 if s.deep else 1)
    def play(s, who, note, t, v=.7, dur=None, swell=None, level=0, loose=.005, seat=None, back=None, fall=None):
        """One note. v picks the layer it was recorded at as well as how loud it is. swell: [(seconds in, loudness)]."""
        folder, off, pan, far, base = BAND[who]; m = midi(note); s.deep = who == "bass"; dur = dur or s.damp.get(who); pool = by[folder]; keys = sorted({x["named"] + off for x in pool}, key=lambda k: abs(k - m + .1)); near = [x for x in pool if x["named"] + off == keys[0]]
        if abs(keys[0] - m) > 5: raise ValueError(f"{who} has nothing near {note}: {keys[0]}")
        layers = {}
        for x in near: layers.setdefault(layer(x["p"]), []).append(x)
        order = sorted(layers); pick = layers[order[min(len(order) - 1, int(v * len(order)))]]; k = (who, keys[0]); s.turn[k] = s.turn.get(k, -1) + 1; x = pick[s.turn[k] % len(pick)]
        cents = pitch(x, keys[0]); a = raw(x["p"])[x["on"]:]
        if dur: a = a[:int((dur + .6) * SR * 1.5)]
        else: a = a[:int(3.2 * SR)]
        a = varispeed(a, 2 ** ((m - keys[0] - cents / 100) / 12)); a = a / x["rms"] * .1; e = np.ones(len(a)); q = np.arange(len(a)) / SR
        if swell: e *= np.interp(q, [p[0] for p in swell], [p[1] for p in swell])
        if fall: e *= np.exp(-q / fall * 2.3)
        if dur: e *= np.clip(1 - (q - dur) / .12, 0, 1) ** 1.5
        k = min(len(a), 48); e[:k] *= np.linspace(0, 1, k); k = min(len(a), 1200); e[-k:] *= np.linspace(1, 0, k)
        s.put(a * e[:, None], t + (s.r.normal(0, loose) if loose else 0), db(level + base) * (v if swell else v ** 1.5) * (1 + s.r.normal(0, .05)), pan if seat is None else seat, far if back is None else back)
    def hit(s, p, t, level=0, pan=0, back=.4, lo=None, hi=None, dur=None, fade=.03, speed=1, start=0, swell=None):
        a = raw(p)[start:]; x = next(y for y in takes if y["p"] == p); a = a if start else a[x["on"]:]
        s.sound(a / x["rms"] * .1, t, level, pan, back, lo, hi, dur, fade, speed, swell, 'Drum' in p or 'Timp' in p)
    def sound(s, a, t, level=0, pan=0, back=.3, lo=None, hi=None, dur=None, fade=.03, speed=1, swell=None, deep=False):
        s.deep = deep; a = varispeed(a, speed) if speed != 1 else a.copy()
        if dur: a = a[:int((dur + fade) * SR)]
        if lo or hi: a = shape(a, lo, hi)
        if swell: a = a * np.interp(np.arange(len(a)) / SR, [p[0] for p in swell], [p[1] for p in swell])[:, None]
        k = min(len(a), 60); a[:k] *= np.linspace(0, 1, k)[:, None]; k = min(len(a), int(fade * SR)); a[-k:] *= (np.linspace(1, 0, k) ** 1.5)[:, None]; s.put(a, t, db(level), pan, back)
    def shut(s, a, b):
        """Everyone stops at once: only the hall goes on."""
        g = np.interp(np.arange(s.n) / SR, [a - .012, a, b, b + .004], [1, 0, 0, 1])[:, None]; s.dry *= g; s.low *= g; s.send *= g
    def mix(s, wet=.5):
        if s.ride: g = db(np.interp(np.arange(s.n) / SR, [at(b) for b, _ in s.ride], [v for _, v in s.ride]))[:, None]; s.dry *= g; s.low *= g; s.send *= g
        n = 1 << int(np.ceil(np.log2(s.n + len(s.ir)))); pre = int(.014 * SR); w = np.fft.irfft(np.fft.rfft(shape(s.send, 260, 8000), n, axis=0) * np.fft.rfft(s.ir, n, axis=0), n, axis=0)[:s.n]; w = np.vstack([np.zeros((pre, 2)), w[:-pre]])
        if s.hush: a, b = s.hush; w *= np.interp(np.arange(s.n) / SR, [a, a + .16, b - .01, b], [1, 0, 0, 1])[:, None]
        top = shape(s.dry, 105); return shelf(top - bell(top, 320, .5) * .28, 4200, 4.5) + s.low + w * wet
def layer(p): q = re.search(r"_v(?:l)?(\d)", p); return int(q[1]) if q else dict(pp=0, soft=1, p=1, mp=2, med=2, mf=3, f=4, loud=5, ff=5, fff=6).get(next((w for w in re.split(r"[_\d.]", os.path.basename(p)) if w in ("pp", "soft", "mp", "med", "mf", "f", "loud", "ff", "fff")), "mf"))

def dog(i): return np.load(f"{FOLEY}/{i}.npy").astype(np.float64)
def cut(x, a, d): return x[int(a * SR):int((a + d) * SR)].copy()
def even(x, to=.1): return x / np.sqrt((x ** 2).mean() + 1e-12) * to
_ball, _bark, _claw, _land, _woof, _coll = dog(788264), dog(192236), dog(461524), dog(827435), dog(630648), dog(531774)
BALLS = [cut(_ball, a - .006, .16) for a in (.127, .642, 1.207)]; BALLS = [b / np.abs(b).max() * .5 for b in BALLS]
FAR = cut(dog(533410), 5.143, .1); FAR = FAR / np.abs(FAR).max() * .5
CLAWS = [even(shape(cut(_claw, a - .004, .055), 1600, 9000)) for a in (.312, .655, 1.075, 1.262, 1.315, 1.372, 1.492, 1.705)]
PADS = [even(shape(cut(_land, a, .12), 55, 420)) for a in (.722, .972)] + [even(shape(cut(_ball, a, .09), 55, 300)) for a in (.642, 1.207)]
TAGS = [even(shape(cut(_coll, a, d), 2600, 9000)) for a, d in ((.06, .33), (.64, .14))]
# A miniature dachshund barks on a D; a tone down it sings the chord's own C.
BARKS = dict(dachshund=[(cut(_bark, 4.128, .36), 2 ** (-2.0 / 12)), (cut(_bark, 5.789, .30), 2 ** (-1.8 / 12))], bigger=[(cut(_bark, 4.128, .36), 2 ** (-6.9 / 12)), (cut(_bark, 5.789, .30), 2 ** (-6.6 / 12))], small=[(cut(_woof, .735, .34), 2 ** (-3.3 / 12)), (cut(_woof, .735, .34), 2 ** (-2.4 / 12))])
def bark(d, kind, which, t, level=0, pan=0): a, sp = BARKS[kind][which]; d.sound(even(shelf(a, 3500, -4)), t, level, pan, .3, 130, 9500, None, .09, sp)
def paw(d, t, pan, size, i, level=0):
    k = d.r.integers(len(CLAWS)); d.sound(CLAWS[k], t, level - 13 - size * 5, pan, .28, None, None, None, .02, 1.12 - .3 * size + d.r.normal(0, .04)); d.sound(PADS[i % len(PADS)], t, level - 14 + size * 9 + (1.5 if i % 2 else 0), pan * .8, .3, None, None, None, .03, 1.25 - .45 * size, None, True)

at = lambda b: b * B
CYM, TIMP, DRUM, BLOCK = "Struck_Idiophones/Suspended_Cymbal_1/susCymb1_", "Timpani_1/", "Struck_Membranophones/Bass_Drum_1/BDrumNew_hit_", "Struck_Idiophones/Woodblock/wood_"

def timp_pitch():
    o = {}
    for i in range(1, 6):
        x = next(y for y in takes if y["p"] == f"{TIMP}Hit/Timpani{i}_Hit_v3_rr{3 if i == 1 else 1}_Sum.wav"); m = raw(x["p"]).mean(1)[4800:4800 + 48000]; X = np.abs(np.fft.rfft(m * np.hanning(len(m)), 1 << 18)); f = np.fft.rfftfreq(1 << 18, 1 / SR); k = (f > 60) & (f < 230); o[i] = 69 + 12 * np.log2(f[k][X[k].argmax()] / 440)
    return o
KETTLE = timp_pitch(); print("kettles", {k: round(v, 2) for k, v in KETTLE.items()})
def timp(d, note, t, v=3, level=0, roll=None, swell=None, dur=None):
    m = midi(note); i = min(KETTLE, key=lambda k: abs(KETTLE[k] - m)); sp = 2 ** ((m - KETTLE[i]) / 12)
    if roll: p = next(y["p"] for y in takes if y["p"].startswith(f"{TIMP}Roll/Timpani{i}_Roll_v{4 if i == 5 else 5}")); d.hit(p, t, level, .22, .5, None, None, roll, .02, sp, 0, swell)
    else: p = next(y["p"] for y in takes if y["p"].startswith(f"{TIMP}Hit/Timpani{i}_Hit_v{v}")); d.hit(p, t, level, .22, .5, dur=dur, fade=.12, speed=sp)

def intro(d):
    # The faders, by beat: the chase comes from far off, the logo is held back so that the boop is the biggest thing here.
    d.ride = [(3.9, 2), (4, -8), (6.9, -5.5), (8.4, -3.5), (9.4, -2), (10.95, 2.5), (11, 4), (11.9, 4), (11.95, 1), (13.5, -5), (14.9, 1), (15.02, 1), (15.7, -3), (16.985, -3), (16.995, 4), (17.6, 2), (17.75, 1), (19.4, 0), (19.9, -3), (20.95, -3), (21.05, 0), (22.9, -1), (25, -1)]
    for i, b in enumerate((1, 2, 3)): d.sound(BALLS[i], at(b) - .003, 2 + i * 1.5, -.5 + i * .5, .55, None, None, None, .02, 1, None, True); d.play("violas" if i < 2 else "violins", ("G3", "A3", "C4")[i], at(b), .3, level=-3, seat=-.5 + i * .5, back=.5)
    d.sound(FAR, at(3.62), -9, .8, .6); d.sound(TAGS[1], at(3.8), -24, -.9, .5)
    # A gallop is heard as its two landings a stride; far off, only those carry.
    steps = [x for i, x in enumerate(json.load(open(STEPS))) if x[1] > 1 or i % 2 == 0]
    for i, (t, p, pan, unit) in enumerate(steps): paw(d, t, pan * .85, min(1, unit / 16), i, 1 + min(p, 4) * .8)
    d.damp = dict(bass=.3, violas=.16, violins=.15)
    # The dog, sneaking: a bassoon, low, on the tips of its toes.
    theme = [(4, "A2", .75), (4.5, "C3", .5), (4.75, "D3", .5), (5, "D#3", .72), (5.25, "E3", .6), (5.75, "C3", .5), (6, "A2", .72), (6.25, "C3", .5), (6.5, "B2", .6), (6.75, "G#2", .6),
             (7, "F2", .8), (7.25, "A2", .6), (7.5, "C3", .7), (7.75, "B2", .6), (8, "C3", .75), (8.25, "A2", .6), (8.5, "G2", .85), (8.75, "B2", .7), (9, "D3", .8), (9.25, "F3", .8), (9.5, "E3", .9), (9.75, "G#3", .85), (10, "B3", .9), (10.25, "D4", .9), (10.5, "E4", .9), (10.75, "F4", .9)]
    for b, n, v in theme: d.play("bassoon", n, at(b), v, level=5, dur=.085 if any(abs(q[0] - b - .25) < .01 for q in theme) or b == 10.75 else .13, loose=.003)
    for b, n in ((4, "A1"), (5, "E2"), (6, "A1"), (7, "F1"), (7.5, "C2"), (8, "F1"), (8.5, "G1"), (9, "D2"), (9.5, "E1"), (10, "E1"), (10.25, "B1"), (10.5, "E1"), (10.75, "B1")): d.play("bass", n, at(b), .62 + (b - 4) * .05, level=4, dur=.16 if b > 9.9 else .24)
    # The others tiptoe after it on the off beats.
    for b, ch in ((4.5, "C4 E4"), (5.5, "C4 E4"), (6.5, "B3 D4"), (7.25, "C4 F4"), (7.75, "C4 F4"), (8.25, "C4 F4"), (8.75, "D4 G4"), (9.25, "D4 F4")):
        for i, n in enumerate(ch.split()): d.play(("violas", "violins")[i], n, at(b), .62 + (b - 4) * .05, level=(5, 3)[i], loose=.003)
    # From the third crossing they take up their bows.
    seq = [(8.5 + i * .25, n) for i, n in enumerate("G3 D4 B3 D4 E3 B3 G#3 D4 E3 B3".split())]
    for i, (b, n) in enumerate(seq): d.play("violas_bow", n, at(b), .55 + i * .035, level=4, fall=.5); d.play("cellos_bow", midi(n) - 12, at(b), .55 + i * .035, level=4, fall=.5)
    for i, n in enumerate("E4 G#4 B4 D5".split()): d.play("violins_bow", n, at(9.5 + i * .125), .5 + i * .05, level=3, fall=.4)
    for i, n in enumerate("E5 F5 F#5 G5 G#5 A5 A#5 B5".split()): d.play("violins_bow", n, at(10 + i * .125), .62 + i * .04, level=3, fall=.35)
    d.play("horn", "E3", at(9.5), .8, 1.0, [(0, .15), (at(1.5), 1)], level=1); d.play("horn", "B3", at(9.5), .8, 1.0, [(0, .1), (at(1.5), .9)], level=0)
    timp(d, "E2", at(9.5), roll=at(1.5), swell=[(0, .06), (at(.8), .3), (at(1.5), 1)], level=1)
    x = next(y for y in takes if y["p"] == CYM + "cresc_1.5s.wav"); a = raw(x["p"]); e = np.convolve((a.mean(1)) ** 2, np.ones(2400) / 2400, "same"); top = int(e.argmax()); d.sound(even(a[max(0, top - int(1.0 * SR)):top + 2400]), at(11) - min(1.0, top / SR), -9, -.2, .5, 300, 9000)
    d.shut(at(11) - .004, at(11) - .002)
    hush = at(11); d.hit(DRUM + "v7_rr1_Sum.wav", hush, 2, 0, .5, dur=.2, fade=.15); timp(d, "E2", hush, 4, 0, dur=.2)
    for who, n in (("bass", "E1"), ("cellos", "E2"), ("violas", "B3"), ("violins", "E4")): d.play(who, n, hush, .95, level=2, dur=.22, loose=.002)
    d.shut(hush + .24, at(11.95)); d.hush = (hush + .2, at(11.97)); d.damp = {}
    # An eye opens. It looks. It blinks.
    d.play("bass", "G1", at(12), .5, level=0, dur=.5); d.play("harp", "D4", at(12), .6, level=0); d.play("harp", "G4", at(12) + .07, .6, level=0); d.play("bassoon", "G2", at(12), .5, level=1)
    d.play("violas", "D4", at(12.8), .5, level=3, dur=.07, loose=0); d.hit(BLOCK + "click_pp_rr1.wav", at(12.8), -14, .1, .5, hi=2600); d.play("violins", "G4", at(13.1), .5, level=3, dur=.07, loose=0); d.hit(BLOCK + "click_pp_rr2.wav", at(13.1), -15, -.1, .5, hi=2600)
    # Back, and back: the hall leans in on the dominant and the harp runs up into the logo.
    up = [(0, .12), (at(.9), .45), (at(1.95), 1)]
    for who, n, l in (("cellos_long", "G2", -5), ("cellos_long", "D3", -8), ("violas_long", "F3", -8), ("violas_long", "B3", -9), ("violins_long", "D4", -9), ("violins_long", "G4", -9)): d.play(who, n, at(13) - .1, .9, at(2) + .1, up, level=l)
    d.play("horn", "G3", at(13.6), .5, at(1.4), [(0, .15), (at(1.4), 1)], level=1)
    gl = "G3 A3 B3 C4 D4 E4 F4 G4 A4 B4 C5 D5 E5 F5 G5 A5 B5".split()
    for i, n in enumerate(gl): d.play("harp", n, at(13.75 + 1.25 * (i / len(gl)) ** .78), .4 + i * .02, level=-3 + i * .25, loose=.003)
    # The logo, held.
    for who, n, l in (("bass", "C2", 0), ("cellos", "G2", 1), ("violas", "E4", 2), ("violins", "B4", 1), ("harp", "C3", -1), ("harp", "G3", -1), ("harp", "E5", -1), ("marimba", "C4", -3)): d.play(who, n, at(15), .7, level=l)
    timp(d, "C3", at(15), 2, -6)
    hold = [(0, .5), (.35, .75), (at(1.6), .35), (at(1.95), .1)]
    for who, n, l in (("cellos_long", "C3", -11), ("violas_long", "G3", -12), ("violas_long", "E4", -12), ("violins_long", "B4", -13)): d.play(who, n, at(15) - .06, .8, at(1.9), hold, level=l)
    for i, (b, n) in enumerate(((16, "E5"), (16.36, "D5"), (16.62, "B4"), (16.83, "G4"))): d.play("violins", n, at(b), .5 + i * .05, level=1)
    # Boop. Everyone.
    boop = at(17); d.sound(BALLS[1], boop - .003, 6, 0, .35, deep=True); d.hit(DRUM + "v3_rr1_Sum.wav", boop, -3, 0, .5); timp(d, "C3", boop, 3, -2); d.hit(CYM + "hit_mp1.wav", boop, -15, -.25, .5, 250, 8000, 3.2, .8)
    for who, n, l in (("bass", "C2", 1), ("cellos", "C3", 2), ("cellos", "G2", 0), ("violas", "G3", 2), ("violas", "E4", 2), ("violins", "C5", 2), ("violins", "G4", 2), ("marimba", "C4", -2), ("marimba", "G4", -2)): d.play(who, n, boop, .85, level=l, loose=.003)
    for i, n in enumerate("C3 G3 C4 E4 G4 C5 D5 G5".split()): d.play("harp", n, boop + i * .021, .72, level=-2, loose=.002)
    bloom = [(0, .04), (.08, .3), (.34, 1), (at(1.2), .55), (at(4.5), .42), (at(6.6), 0)]
    for who, n, l in (("cellos_long", "C3", -10), ("cellos_long", "G3", -12), ("violas_long", "C4", -14), ("violas_long", "E4", -13), ("violins_long", "G4", -14), ("violins_long", "D5", -14)): d.play(who, n, boop - .08, .9, at(6.7), bloom, level=l)
    for n, l in (("C3", -6), ("G3", -7), ("E4", -9)): d.play("horn", n, boop, .55, at(2.6), [(0, .5), (.25, 1), (at(1.4), .55), (at(2.6), 0)], level=l)
    # waffle, a letter a note, plucked and struck together.
    for i, n in enumerate("C4 E4 G4 A4 C5 E5".split()):
        t = at(17.75 + i * .25) + .05; pan = -.4 + i * .16; d.play("marimba", n, t, .75 + i * .03, level=3, seat=pan, loose=.002); d.play("violins", midi(n) + (12 if i < 3 else 0), t, .7, level=3, seat=pan, loose=.003); d.play("harp", n, t, .6, level=-3, loose=.002)
    for b, n in ((18, "A1"), (18.5, "G1"), (19, "C2")): d.play("bass", n, at(b), .62, level=0, dur=.32)
    for n in ("E3", "G3"): d.play("bassoon", n, at(19.25), .55, level=3)
    d.play("bassoon", "C3", at(19), .6, level=4)
    # (The barks are mixed on their own, so another dog can be tried.) The band answers.
    for b in (20, 20.5): d.sound(TAGS[1], at(b) + .1, -27, .05, .3)
    for b, a, z in ((21, "G3", "D4"), (21.25, "B3", "F4")): d.play("violas", a, at(b), .6, level=3); d.play("violins", z, at(b), .6, level=3)
    d.play("bass", "G1", at(21), .5, level=0, dur=.3)
    # Down into the sign-in screen.
    for i, n in enumerate("G4 E4 D4 C4".split()): d.play("marimba", n, at(21.5 + .35 + i * .3), .55, level=2, seat=-.1 * i); d.play("harp", midi(n) - 12, at(21.85 + i * .3), .5, level=-2)
    for i, n in enumerate("C3 D3 E3".split()): d.play("bassoon", n, at(22 + i * .3), .5, level=2)
    end = at(23)
    for who, n, l in (("bass", "C2", 0), ("cellos", "G2", 1), ("violas", "E4", 1), ("violins", "G4", 1), ("harp", "C3", -1), ("harp", "G3", -1), ("harp", "E4", -1), ("harp", "C5", -1), ("bassoon", "C2", 1)): d.play(who, n, end + (.02 if who == "harp" else 0), .5, level=l)
def barks(d, kind, level=-1): [bark(d, kind, i, at((20, 20.5)[i]) - .006, level - i * .8) for i in range(2)]

def calm(d):
    for i, n in enumerate("C3 G3 C4 E4 G4".split()): d.play("harp", n, .05 + i * .03, .6, level=-3)
    d.play("bass", "C2", .05, .5, level=3); [d.play(w, n, .02, .8, 2.4, [(0, .2), (.5, .8), (2.4, 0)], level=l) for w, n, l in (("cellos_long", "C3", -7), ("violas_long", "G3", -8), ("violins_long", "E4", -9))]
def calm_bark(d, kind): bark(d, kind, 1, .95, -4)

COATS = "C4 D4 E4 G4 A4 C5 D5 E5".split()
def c_hello(d, kind="dachshund"):
    bark(d, kind, 0, .0, -3); bark(d, kind, 1, .24, -4); t = .52
    for i, (w, n, l) in enumerate((("bass", "C2", 3), ("violas", "E4", -2), ("violins", "G4", -2), ("marimba", "C5", -4), ("harp", "C3", -4), ("harp", "G3", -5), ("harp", "E4", -5), ("harp", "C5", -6))): d.play(w, n, t + max(0, i - 3) * .03, .62, level=l)
def two(a, b):
    def f(d): d.play("violas", a, .01, .5, loose=0); d.play("marimba", a, .01, .4, level=-8, loose=0); d.play("violins", b, .1, .55, loose=0, seat=-.2); d.play("marimba", b, .1, .45, level=-7, loose=0)
    return f
def c_light(d): d.play("violins", "E5", .01, .6, loose=0, seat=-.1); d.play("harp", "E5", .01, .5, level=-6, loose=0, seat=.1); d.play("harp", "B4", .035, .4, level=-10, loose=0, seat=.1)
def c_dark(d): d.play("cellos", "E2", .01, .6, loose=0, seat=.05); d.play("harp", "E3", .01, .45, level=-7, loose=0, seat=-.1)
def c_sync(d): d.play("cellos", "E2", .01, .55, loose=0, seat=.1); d.play("violins", "E5", .13, .5, level=-2, loose=0, seat=-.15)
def coat(n):
    def f(d): d.play("marimba", n, .01, .62, loose=0, seat=0); d.play("violins", midi(n) + 12 if midi(n) < 67 else n, .01, .42, level=-9, loose=0, seat=0)
    return f
def c_icon(d): d.play("violins", "D5", .01, .42, level=-3, loose=0, dur=.12); paw(d, .27, 0, .55, 1, 3); d.play("cellos", "G2", .275, .55, level=0, loose=0, seat=0); d.play("marimba", "G4", .275, .4, level=-8, loose=0, seat=0)
def c_flip(d): d.hit(BLOCK + "click_pp_rr2.wav", .008, -8, 0, .2, 120, 3200, .12, .06, .84); d.play("violas", "A4", .01, .3, level=-9, loose=0, seat=0, dur=.12)
def c_dive(d):
    for i, n in enumerate("C3 E3 G3 A3 C4 E4 G4 A4 C5 E5".split()): d.play("cellos" if i < 3 else "violas" if i < 6 else "violins", n, .01 + .06 * i, .5 + i * .02, seat=-.7 + i * .15, level=-1); d.play("marimba", midi(n), .01 + .06 * i, .45, level=-7, seat=-.7 + i * .15) if i > 1 else None
    d.play("bass", "C2", .01, .7, level=4); t = .68; [d.play(w, n, t, .7, level=l) for w, n, l in (("bass", "C2", 3), ("violins", "G5", -3), ("harp", "C4", -4), ("harp", "E4", -5), ("harp", "C5", -5))]; paw(d, t, .4, .5, 1, 0)
def c_open(d):
    for i, n in enumerate("C3 G3 D4 E4 G4 D5".split()): d.play("harp", n, .02 + i * .045, .55, level=-1, loose=.002)
    d.play("bass", "C2", .02, .55, level=2); [d.play(w, n, 0, .8, 2.3, [(0, .15), (.35, .9), (2.3, 0)], level=l) for w, n, l in (("cellos_long", "C3", -9), ("violas_long", "G3", -10), ("violins_long", "D4", -11), ("violins_long", "E4", -11))]
CUES = dict(hello=(c_hello, 2.0, -19), next=(two("G4", "C5"), .9, -24), back=(two("C5", "G4"), .9, -24), light=(c_light, 1.1, -24), dark=(c_dark, 1.1, -24), sync=(c_sync, 1.1, -24), icon=(c_icon, 1.0, -23), flip=(c_flip, .35, -28), dive=(c_dive, 2.4, -20), open=(c_open, 2.8, -22), **{f"hello-{k}": (lambda d, k=k: c_hello(d, k), 2.0, -19) for k in ("bigger", "small")}, **{f"coat{i}": (coat(n), 1.0, -24) for i, n in enumerate(COATS)})

def loud(x, whole=False):
    """Loudness as heard (K weighting): the whole piece, or its loudest 0.4 s."""
    y = shelf(shape(x, 38), 1700, 4); w = int(.4 * SR); p = np.convolve((y ** 2).sum(1), np.ones(w) / w)[w // 4 :: w // 4]; l = -.691 + 10 * np.log10(p + 1e-12)
    if not whole: return l.max()
    g = l > -70; q = 10 * np.log10((10 ** (l[g] / 10)).mean()); g &= l > q - 10; return 10 * np.log10((10 ** (l[g] / 10)).mean())
def glue(x, over=-17, ratio=2.0):
    """A slow, light hand on the bus."""
    e = np.sqrt(np.maximum(np.convolve((x ** 2).mean(1), np.exp(-np.arange(int(.12 * SR)) / (.03 * SR)) / (.03 * SR))[:len(x)], 1e-12)); g = np.minimum(0, (over - 20 * np.log10(e)) * (1 - 1 / ratio)); k = np.hanning(2400); return x * db(np.convolve(g, k / k.sum(), "same"))[:, None]
def limit(x, top=-1.5):
    """Never over top, between the samples either."""
    n = len(x); X = np.fft.rfft(x, axis=0); X4 = np.zeros((2 * n + 1, 2), complex); X4[:len(X)] = X; p = np.abs(np.fft.irfft(X4, 4 * n, axis=0) * 4).max(1).reshape(n, 4).max(1); w = int(.004 * SR); q = np.lib.stride_tricks.sliding_window_view(np.pad(p, w), 2 * w + 1).max(1); g = np.minimum(1, db(top) / np.maximum(q, 1e-9)); k = np.hanning(2 * w + 1); return x * np.convolve(np.pad(g, w, "edge"), k / k.sum(), "valid")[:, None], 20 * np.log10(g.min())
def save(name, x):
    x = shape(x, 28); f = int(.02 * SR); x[-f:] *= np.linspace(1, 0, f)[:, None]; d = np.random.default_rng(1).uniform(-1, 1, (2, *x.shape)).sum(0) / 65536
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "f32le", "-ar", str(SR), "-ac", "2", "-i", "-", "-c:a", "flac", "-sample_fmt", "s16", os.path.join(OUT, name + ".flac")], input=np.clip(x + d, -1, 1).astype("<f4").tobytes(), check=True)

if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True); only = sys.argv[6:]
    if not only or "intro" in only:
        d = Desk(LENGTH, 1.35); intro(d); m = glue(d.mix(.3)); dogs = {}
        for k in BARKS: e = Desk(LENGTH, 1.35); barks(e, k); dogs[k] = e.mix(.3)
        g = db(-17.5 - loud(m + dogs["dachshund"], True)); m *= g
        # The dog a little above the band, whichever dog it is.
        for k, y in dogs.items(): dogs[k] = y * db(-13.5 - loud(y))
        both, red = limit(m + dogs["dachshund"]); gain = np.minimum(1, 1); print(f"intro {loud(both, True):.1f} LUFS, limiter {red:.1f} dB"); m, r2 = limit(m, -2.5); save("intro", m)
        for k, y in dogs.items(): save("bark-" + k, limit(y, -4)[0]); print(k, f"{loud(y):.1f}", f"sum peak {20*np.log10(np.abs(m + limit(y, -4)[0]).max()):.1f}")
    if not only or "calm" in only:
        d = Desk(3.2, 1.6); calm(d); m = d.mix(.5); m *= db(-20 - loud(m)); save("calm", limit(m)[0])
        for k in BARKS: e = Desk(3.2, 1.6); calm_bark(e, k); y = e.mix(.4); save("calm-bark-" + k, limit(y * db(-19 - loud(y)))[0])
    for k, (f, n, l) in CUES.items():
        if only and "cues" not in only and k not in only: continue
        d = Desk(n, .55 if n < 1.5 else 1.1); f(d); m = d.mix(.3 if n < 1.5 else .42); m, r = limit(m * db(l - loud(m)), -3); save(k, m); print(f"{k:7s} {loud(m):.1f} LUFS max, limiter {r:.1f}")
