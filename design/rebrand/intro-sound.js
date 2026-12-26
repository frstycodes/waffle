// What the first launch and setup sound like: recordings, arranged and mixed by sound/score.py on the beats intro.js draws to.
const RATE = 48000, kept = {};
/// A finished sound, ready to play. The barks are apart from the band, so another dog can be tried.
const load = async (id, tries = 3) => { try { const r = await fetch(`sound/${id}.flac`); if (!r.ok) throw new Error(`${id}: ${r.status}`); return await new OfflineAudioContext(2, 1, RATE).decodeAudioData(await r.arrayBuffer()); } catch (e) { if (tries < 2) { delete kept[id]; throw e; } return load(id, tries - 1); } };
export const heard = id => kept[id] ??= load(id);
export const DOGS = { dachshund: "Dachshund", bigger: "Deeper", small: "Another small dog" };
// After the intro only two moments have a sound; what's pressed during setup has none.
export const CUES = {
  hello: { label: "Signed in", say: "Two barks, then the band and a rolled harp." },
  open: { label: "Waffle opens", say: "A rolled harp over soft strings, under the ripple." },
};
