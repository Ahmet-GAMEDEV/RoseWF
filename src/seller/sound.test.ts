import assert from "node:assert/strict";
import { mock, test } from "node:test";
import { IDLE_CLOSE_MS, playOfferSound, playSaleSound, playWatchlistSound } from "./sound.ts";

// The idle close waits seconds; here the clock only moves when a test says so.
mock.timers.enable({ apis: ["setTimeout"] });

const LONG_AFTER = IDLE_CLOSE_MS + 60_000;

const playAll = () => {
  playOfferSound(true);
  playOfferSound(false);
  playSaleSound();
  playWatchlistSound();
};

// In this order: the module keeps the first context it manages to create, until it is idle.
test("without Web Audio the sounds are silently skipped", () => {
  assert.equal(globalThis.AudioContext, undefined);
  assert.doesNotThrow(playAll);
});

test("a context that cannot be created is swallowed", () => {
  globalThis.AudioContext = class { constructor() { throw new Error("no device"); } } as never;
  assert.doesNotThrow(playAll);
});

test("an accepted offer rises and a low one falls", () => {
  const played: number[] = [];
  const param = () => ({ value: 0, setValueAtTime() {}, exponentialRampToValueAtTime() {} });
  globalThis.AudioContext = class {
    state = "running";
    currentTime = 0;
    destination = {};
    createGain() { return { gain: param(), connect() {} }; }
    createOscillator() {
      const frequency = param();
      return { frequency, type: "", connect() {}, start: () => played.push(frequency.value), stop() {} };
    }
  } as never;
  playOfferSound(true);
  assert.deepEqual(played.splice(0), [587, 880]);
  playOfferSound(false);
  assert.deepEqual(played.splice(0), [330, 277]);
  // Unlike both of the other sounds: three rising bells, above them.
  playWatchlistSound();
  assert.deepEqual(played.splice(0), [1047, 1319, 1568]);
  // This context has no `close`: it is let go of all the same.
  assert.doesNotThrow(() => mock.timers.tick(LONG_AFTER));
});

/** Counts the contexts opened and closed; each starts in `state`. */
function fakeAudio(state: "running" | "suspended", resume: () => Promise<void> = () => Promise.resolve()) {
  const seen = { opened: 0, closed: 0, notes: 0 };
  const param = () => ({ value: 0, setValueAtTime() {}, exponentialRampToValueAtTime() {} });
  globalThis.AudioContext = class {
    state = state;
    currentTime = 0;
    destination = {};
    constructor() { seen.opened++; }
    createGain() { return { gain: param(), connect() {} }; }
    createOscillator() { return { frequency: param(), type: "", connect() {}, start: () => { seen.notes++; }, stop() {} }; }
    resume() { return resume(); }
    // A close that fails must not surface as an unhandled rejection either.
    close() { seen.closed++; return Promise.reject(new Error("closed")); }
  } as never;
  return seen;
}

test("an idle context is closed and the next sound opens a new one", () => {
  const seen = fakeAudio("running");
  playSaleSound(); // Its last note ends at 0.55 s.
  mock.timers.tick(IDLE_CLOSE_MS + 500);
  assert.deepEqual(seen, { opened: 1, closed: 0, notes: 3 });
  mock.timers.tick(100);
  assert.deepEqual(seen, { opened: 1, closed: 1, notes: 3 });

  playSaleSound();
  assert.deepEqual(seen, { opened: 2, closed: 1, notes: 6 });
  mock.timers.tick(LONG_AFTER);
  assert.equal(seen.closed, 2);
});

test("a new sound restarts the wait on the same context", () => {
  const seen = fakeAudio("running");
  playSaleSound();
  mock.timers.tick(IDLE_CLOSE_MS);
  playSaleSound();
  mock.timers.tick(IDLE_CLOSE_MS);
  assert.deepEqual(seen, { opened: 1, closed: 0, notes: 6 });
  mock.timers.tick(LONG_AFTER);
  assert.equal(seen.closed, 1);
});

test("a context that never resumes in time is closed too, and stays silent", async () => {
  let resumed = () => {};
  const seen = fakeAudio("suspended", () => new Promise(resolve => { resumed = resolve; }));
  playSaleSound();
  mock.timers.tick(LONG_AFTER);
  resumed();
  await Promise.resolve();
  assert.deepEqual(seen, { opened: 1, closed: 1, notes: 0 });
});
