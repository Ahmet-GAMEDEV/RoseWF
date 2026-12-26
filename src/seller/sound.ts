// Alert sounds, synthesized with Web Audio: no sound files, no packages.

/** Frequency in Hz, start and length in seconds. */
type Note = [frequency: number, start: number, length: number];

const PEAK = 0.16;

let context: AudioContext | null = null;

function schedule(audio: AudioContext, notes: Note[], wave: OscillatorType) {
  for (const [frequency, start, length] of notes) {
    const at = audio.currentTime + start;
    const oscillator = audio.createOscillator();
    const gain = audio.createGain();
    oscillator.type = wave;
    oscillator.frequency.value = frequency;
    // A quick fade in and a long fade out, so nothing clicks. Exponential ramps cannot reach 0.
    gain.gain.setValueAtTime(0.0001, at);
    gain.gain.exponentialRampToValueAtTime(PEAK, at + 0.02);
    gain.gain.exponentialRampToValueAtTime(0.0001, at + length);
    oscillator.connect(gain);
    gain.connect(audio.destination);
    oscillator.start(at);
    oscillator.stop(at + length);
  }
}

/** Silent wherever there is no audio: a missing sound must never break an alert. */
function play(notes: Note[], wave: OscillatorType) {
  try {
    if (!globalThis.AudioContext) return;
    context ??= new globalThis.AudioContext();
    const audio = context;
    if (audio.state !== "suspended") return schedule(audio, notes, wave);
    audio.resume().then(() => schedule(audio, notes, wave)).catch(() => {});
  } catch {
    // No output device, or the webview refused.
  }
}

/** A rising chime for an offer to accept, two falling tones for one to look at twice. */
export function playOfferSound(accept: boolean) {
  if (accept) play([[587, 0, 0.35], [880, 0.14, 0.5]], "sine");
  else play([[330, 0, 0.16], [277, 0.2, 0.24]], "triangle");
}

/** Three quick high bells for a price that reached its target. */
export function playWatchlistSound() {
  play([[1047, 0, 0.22], [1319, 0.13, 0.22], [1568, 0.26, 0.6]], "triangle");
}

/** A short bright chord for a finished trade. */
export function playSaleSound() {
  play([[659, 0, 0.3], [831, 0.05, 0.3], [988, 0.1, 0.45]], "sine");
}
