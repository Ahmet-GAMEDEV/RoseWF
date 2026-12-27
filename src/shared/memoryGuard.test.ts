import assert from "node:assert/strict";
import { test } from "node:test";
import { createIdleEvictor, formatMemoryMb, HIDDEN_EVICT_MS, IDLE_EVICT_MS } from "./memoryGuard.ts";

/** An evictor and its timers, with time moved by hand. */
function fake(active: boolean, hidden = false) {
  let now = 0;
  let nextId = 0;
  const timers = new Map<number, { run: () => void; due: number }>();
  const evictions: number[] = [];
  const evictor = createIdleEvictor<number>({
    active,
    hidden,
    onEvict: () => evictions.push(now),
    setTimeout: (run, ms) => {
      timers.set(++nextId, { run, due: now + ms });
      return nextId;
    },
    clearTimeout: id => { timers.delete(id); },
  });
  return {
    ...evictor,
    evictions,
    waiting: () => timers.size,
    advance(ms: number) {
      const end = now + ms;
      for (;;) {
        const next = [...timers].filter(([, t]) => t.due <= end).sort((a, b) => a[1].due - b[1].due)[0];
        if (!next) break;
        timers.delete(next[0]);
        now = next[1].due;
        next[1].run();
      }
      now = end;
    },
  };
}

test("nothing is evicted while in use, hidden or not", () => {
  const e = fake(true);
  e.advance(10 * IDLE_EVICT_MS);
  e.update({ active: true, hidden: true });
  e.advance(10 * IDLE_EVICT_MS);
  assert.deepEqual(e.evictions, []);
  assert.equal(e.waiting(), 0);
});

test("leaving the tab evicts once, after two minutes", () => {
  const e = fake(true);
  e.update({ active: false, hidden: false });
  e.advance(IDLE_EVICT_MS - 1);
  assert.deepEqual(e.evictions, []);
  e.advance(1);
  assert.deepEqual(e.evictions, [120_000]);
  e.advance(10 * IDLE_EVICT_MS);
  assert.equal(e.evictions.length, 1);
});

test("a hidden window evicts after fifteen seconds", () => {
  const e = fake(false, true);
  e.advance(HIDDEN_EVICT_MS - 1);
  assert.deepEqual(e.evictions, []);
  e.advance(1);
  assert.deepEqual(e.evictions, [15_000]);
});

test("hiding shortens a running wait, and showing starts the long one again", () => {
  const e = fake(false);
  e.advance(60_000);
  e.update({ active: false, hidden: true });
  assert.equal(e.waiting(), 1);
  e.advance(10_000);
  e.update({ active: false, hidden: false });
  e.advance(IDLE_EVICT_MS - 1);
  assert.deepEqual(e.evictions, []);
  e.advance(1);
  assert.deepEqual(e.evictions, [190_000]);
});

test("coming back in time cancels the eviction", () => {
  const e = fake(false);
  e.advance(IDLE_EVICT_MS - 1);
  e.update({ active: true, hidden: false });
  e.advance(10 * IDLE_EVICT_MS);
  assert.deepEqual(e.evictions, []);
});

test("repeating the same state does not restart the wait", () => {
  const e = fake(false);
  e.advance(100_000);
  e.update({ active: false, hidden: false });
  e.advance(20_000);
  assert.deepEqual(e.evictions, [120_000]);
});

test("disposing stops the wait for good", () => {
  const e = fake(false);
  e.dispose();
  e.update({ active: false, hidden: true });
  e.advance(10 * IDLE_EVICT_MS);
  assert.deepEqual(e.evictions, []);
  assert.equal(e.waiting(), 0);
});

test("memory sizes read in megabytes with one decimal", () => {
  assert.equal(formatMemoryMb(14.6 * 1024 * 1024), "14.6 MB");
  assert.equal(formatMemoryMb(20 * 1024 * 1024), "20.0 MB");
  assert.equal(formatMemoryMb(0), "0.0 MB");
  for (const unknown of [null, undefined, NaN, Infinity, -1]) assert.equal(formatMemoryMb(unknown), "—");
});
