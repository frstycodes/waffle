// Memory in MB, the only place the page's figures live: the headline, the balls and the captions all come from here.
// Read from the system's own figure (Activity Monitor's Memory) on one Mac, window open and idle: Discord in November
// 2026, the redesigned Waffle in December, with MallocLargeCache=0 as the released app sets it.
// TODO: minimised and in a call come back once they're measured on a release build; the page shows its switch again
// as soon as there are two states here.
export const BALL = 10;
export const STATES = [
  { id: "open", name: "Window open", discord: 750, waffle: [160, 210], note: "No call. Waffle’s number moves with what’s on screen, so the outlined balls are the ones that come and go." },
];
