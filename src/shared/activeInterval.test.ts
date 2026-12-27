import assert from "node:assert/strict";
import { test } from "node:test";
import { createActiveInterval } from "./activeInterval.ts";

const MS = 30_000;

/** The interval under test, with time moved by hand. */
function fake(active: boolean) {
  let now = 0;
  let nextId = 0;
  const timers = new Map<number, { run: () => void; ms: number; due: number }>();
  const calls: number[] = [];
  const interval = createActiveInterval<number>({
    active,
    ms: MS,
    run: () => calls.push(now),
    setInterval: (run, ms) => {
      timers.set(nextId, { run, ms, due: now + ms });
      return nextId++; // The first id is 0: a falsy timer has to be cleared too.
    },
    clearInterval: id => { timers.delete(id); },
  });
  return {
    ...interval,
    calls,
    timers: () => timers.size,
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

test("an active interval first runs after one period", () => {
  const i = fake(true);
  assert.deepEqual(i.calls, []);
  i.advance(2 * MS);
  assert.deepEqual(i.calls, [MS, 2 * MS]);
});

test("while inactive there is no timer to wake up for", () => {
  const i = fake(true);
  i.update(false);
  assert.equal(i.timers(), 0);
  i.advance(100 * MS);
  assert.deepEqual(i.calls, []);
});

test("coming back runs exactly once at once, then a full period later", () => {
  const i = fake(true);
  i.advance(10_000);
  i.update(false);
  i.advance(5 * MS);
  i.update(true);
  assert.deepEqual(i.calls, [160_000]);
  i.advance(MS);
  assert.deepEqual(i.calls, [160_000, 190_000]);
});

test("one that starts inactive waits for its first activation", () => {
  const i = fake(false);
  assert.equal(i.timers(), 0);
  i.advance(1000);
  i.update(true);
  assert.deepEqual(i.calls, [1000]);
  assert.equal(i.timers(), 1);
});

test("repeating a state neither runs nor stacks timers", () => {
  const i = fake(true);
  i.update(true);
  i.update(true);
  assert.deepEqual(i.calls, []);
  assert.equal(i.timers(), 1);
  i.update(false);
  i.update(false);
  assert.equal(i.timers(), 0);
});

test("a disposed interval stays silent", () => {
  const i = fake(true);
  i.dispose();
  i.update(false);
  i.update(true);
  i.advance(10 * MS);
  assert.equal(i.timers(), 0);
  assert.deepEqual(i.calls, []);
});
