# The winter welcome's sound: assets/winter/intro.mp3, on the beats src/winter/intro.rs draws to (a test there
# fails if these drift from its own).
#   SOUNDFONT=path/to/MuseScore_General.sf3 python3 tools/winter_intro.py
# A string of fairy lights comes on bulb by bulb, a celesta note each, over a swelling pad; the icon lands on a
# bell and a harp sweep; the hat plops on; a reindeer leaps across to sleigh bells panning with it while a music
# box plays the Jingle Bells chorus, its last note landing on a bright chord as everything lifts away.
import os, random, struct, subprocess, tempfile, wave

import sound_cues as c
from winter_cues import BAS, CEL, GLK, HRP, JINGLE, MBX, OOH, PERC, PZ, STR, TRIANGLE, TUB, V, pitch, play

LIGHTS = 0.2
BULB_STEP = 0.045
BULBS = 12
LAND = 0.62
HAT = 1.02
LEAP = 1.3
OUT = 3.8
LENGTH = 4.4

TAIL = 1.4      # the last chord rings on this long after the picture has gone
LIGHT_NOTES = "G4 A4 C5 D5 E5 G5 A5 C6 D6 E6 G6 A6"
# Jingle Bells' chorus up to its last note, as (note, beats); the last note lands on OUT.
CHORUS = [("E5", 1), ("E5", 1), ("E5", 2), ("E5", 1), ("E5", 1), ("E5", 2), ("E5", 1), ("G5", 1), ("C5", 1.5), ("D5", 0.5)]
BASS = ["C3", "G2", "C3", "G2", "C3", "G2"]     # one a half note, under the chorus


def score():
    events, controllers = [], []

    def note(at, channel, name, velocity, ring=4.0):
        events.append((at, ring, channel, pitch(name), velocity))

    for i, name in enumerate(LIGHT_NOTES.split()):
        at = LIGHTS + i * BULB_STEP
        note(at, CEL, name, 58 - i * 2)
        note(at, V, name, 30 - i)
    # The pad: strings and voices swell under the lights, hold, and open onto the last chord.
    for name in ("C3", "G3", "E4"):
        note(LIGHTS, STR, name, 70, ring=OUT - LIGHTS)
        note(LIGHTS, OOH, name, 44, ring=OUT - LIGHTS)
    controllers += [(LIGHTS, STR, 11, 10), (LAND, STR, 11, 70), (OUT - 0.3, STR, 11, 90), (LIGHTS, OOH, 11, 10), (LAND, OOH, 11, 60)]
    # Landing: a harp sweeps up into it, a bell and a glockenspiel strike, the bass and a triangle under them.
    sweep = "C4 E4 G4 C5 E5 G5 C6".split()
    for i, name in enumerate(sweep):
        note(LAND - 0.2 + i * 0.2 / len(sweep), HRP, name, 50 + i * 4)
    note(LAND, TUB, "C5", 64)
    note(LAND, GLK, "G6", 40)
    note(LAND, BAS, "C2", 70)
    events.append((LAND, 4.0, PERC, TRIANGLE, 40))
    # The hat plops on: a plucked string and one shake of the bells.
    note(HAT, PZ, "G3", 72)
    events.append((HAT, 1.0, PERC, JINGLE, 50))
    # The leap: the chorus on a music box doubled by a celesta, sleigh bells on every beat panning with the reindeer.
    beat = (OUT - LEAP) / sum(beats for _, beats in CHORUS)
    at = LEAP
    for name, beats in CHORUS:
        note(at, MBX, name, 78)
        note(at, CEL, name, 40)
        at += beats * beat
    for i, name in enumerate(BASS):
        note(LEAP + i * 2 * beat, PZ, name, 64)
    steps = round((OUT - LEAP) / beat)
    for i in range(steps):
        when = LEAP + i * beat
        events.append((when, 1.0, PERC, JINGLE, 46 if i % 2 else 60))
        controllers.append((when, PERC, 10, round(20 + 90 * i / steps)))
    # Out: the chorus's last note on a bright C chord, everything ringing on.
    controllers.append((OUT, PERC, 10, 64))
    for channel, names, velocity in ((MBX, "E5", 82), (CEL, "C5 E5 G5", 50), (GLK, "E6 C6", 44), (TUB, "C5", 56), (HRP, "C3 G3 C4 E4 G4 C5", 56), (BAS, "C2", 66)):
        for i, name in enumerate(names.split()):
            note(OUT + (0.03 * i if channel == HRP else 0), channel, name, velocity)
    events.append((OUT, 2.0, PERC, TRIANGLE, 48))
    events.append((OUT, 1.0, PERC, JINGLE, 64))
    dust = [(LAND, 0.9, 0.8, 1), (OUT, 1.3, 1.0, 1)]
    air = [(0, 0.4, 0.6, 0.9)]
    return events, controllers, dust, air


def main():
    rng = random.Random("winter-intro")
    out = os.path.join(os.path.dirname(__file__), "..", "assets", "winter", "intro.mp3")
    os.makedirs(os.path.dirname(out), exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        samples = play(*score(), 0.5, None, OUT + TAIL, -8, rng, tmp, energy=-21)
        with wave.open(os.path.join(tmp, "out.wav"), "wb") as w:
            w.setnchannels(2)
            w.setsampwidth(2)
            w.setframerate(c.RATE)
            w.writeframes(b"".join(struct.pack("<hh", int(l * 32767), int(r * 32767)) for l, r in samples))
        subprocess.run(["lame", "--quiet", "-V", "2", os.path.join(tmp, "out.wav"), out], check=True)
    print(f"{out}: {len(samples) / c.RATE:.2f}s")


if __name__ == "__main__":
    main()
