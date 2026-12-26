// Memory in MB, the only place the page's figures live: the headline, the balls and the captions all come from here.
// TODO: measured by hand in November 2026, before 0.44. Measure again with a release build before publishing.
export const MEASURED = "November 2026";
export const BALL = 10;
export const STATES = [
  { id: "open", name: "Window open", discord: 750, waffle: [50, 100], note: "No call. Waffle’s number moves with what’s on screen, so the outlined balls are the ones that come and go." },
  { id: "small", name: "Minimised", discord: 700, waffle: [5, 10], note: "No call. Discord hardly gives anything back when you put it away." },
  { id: "call", name: "In a call", discord: 700, more: true, waffle: [20, 20], note: "Minimised, with noise suppression and echo cancellation on. Discord uses more than this in a call; 700 MB is its number without one." },
];
