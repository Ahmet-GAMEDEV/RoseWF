import assert from "node:assert/strict";
import { test } from "node:test";
import { playOfferSound, playSaleSound, playWatchlistSound } from "./sound.ts";

const playAll = () => {
  playOfferSound(true);
  playOfferSound(false);
  playSaleSound();
  playWatchlistSound();
};

// In this order: the module keeps the first context it manages to create.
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
});
