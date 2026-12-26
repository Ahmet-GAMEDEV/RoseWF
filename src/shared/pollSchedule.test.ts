import assert from "node:assert/strict";
import { test } from "node:test";
import { createPollSchedule } from "./pollSchedule.ts";

/** A window and its timers, with time moved by hand. */
function fake(startHidden = false) {
  let now = 0;
  let hidden = startHidden;
  let nextId = 0;
  let listener: (() => void) | null = null;
  const timers = new Map<number, { run: () => void; ms: number; due: number }>();
  const calls: number[] = [];
  const stop = createPollSchedule<number>({
    refresh: () => calls.push(now),
    isHidden: () => hidden,
    setInterval: (run, ms) => {
      timers.set(++nextId, { run, ms, due: now + ms });
      return nextId;
    },
    clearInterval: id => { timers.delete(id); },
    onVisibilityChange: changed => {
      listener = changed;
      return () => { listener = null; };
    },
  });
  return {
    calls,
    stop,
    intervals: () => [...timers.values()].map(t => t.ms),
    listening: () => listener !== null,
    setHidden(value: boolean) {
      hidden = value;
      listener?.();
    },
    advance(ms: number) {
      const end = now + ms;
      for (;;) {
        const next = [...timers.values()].filter(t => t.due <= end).sort((a, b) => a.due - b.due)[0];
        if (!next) break;
        now = next.due;
        next.due += next.ms;
        next.run();
      }
      now = end;
    },
  };
}

test("a visible window refreshes at once and then every 2 seconds", () => {
  const w = fake();
  assert.deepEqual(w.calls, [0]);
  w.advance(6000);
  assert.deepEqual(w.calls, [0, 2000, 4000, 6000]);
  assert.deepEqual(w.intervals(), [2000]);
});

test("a window that starts hidden polls every 15 seconds", () => {
  const w = fake(true);
  w.advance(30000);
  assert.deepEqual(w.calls, [0, 15000, 30000]);
});

test("hiding slows down to 15 seconds without an extra call", () => {
  const w = fake();
  w.advance(3000);
  w.setHidden(true);
  assert.deepEqual(w.calls, [0, 2000]);
  assert.deepEqual(w.intervals(), [15000]);
  w.advance(14999);
  assert.deepEqual(w.calls, [0, 2000]);
  w.advance(1);
  assert.deepEqual(w.calls, [0, 2000, 18000]);
});

test("coming back refreshes at once and returns to 2 seconds", () => {
  const w = fake(true);
  w.advance(5000);
  w.setHidden(false);
  assert.deepEqual(w.calls, [0, 5000]);
  assert.deepEqual(w.intervals(), [2000]);
  w.advance(4000);
  assert.deepEqual(w.calls, [0, 5000, 7000, 9000]);
});

test("disposing leaves no timer and no listener behind", () => {
  const w = fake();
  w.setHidden(true);
  w.setHidden(false);
  w.stop();
  const before = w.calls.length;
  assert.deepEqual(w.intervals(), []);
  assert.equal(w.listening(), false);
  w.advance(60000);
  w.setHidden(true);
  assert.equal(w.calls.length, before);
});
