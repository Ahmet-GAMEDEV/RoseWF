import assert from "node:assert/strict";
import { test } from "node:test";
import { createFlash } from "./flash.ts";

/** A flash and its timers, with time moved by hand. */
function fake() {
  let now = 0;
  let nextId = 0;
  const timers = new Map<number, { run: () => void; due: number }>();
  const shown: { value: string | null } = { value: null };
  const flash = createFlash<string, number>({
    ms: 1500,
    set: value => { shown.value = value; },
    setTimeout: (run, ms) => {
      timers.set(nextId, { run, due: now + ms });
      return nextId++; // The first id is 0: a falsy timer has to be cleared too.
    },
    clearTimeout: id => { timers.delete(id); },
  });
  return {
    ...flash,
    shown,
    timers: () => timers.size,
    advance(ms: number) {
      now += ms;
      for (const [id, t] of [...timers]) {
        if (t.due > now) continue;
        timers.delete(id);
        t.run();
      }
    },
  };
}

test("a value is gone after its time", () => {
  const f = fake();
  f.show("a");
  f.advance(1499);
  assert.equal(f.shown.value, "a");
  f.advance(1);
  assert.equal(f.shown.value, null);
});

test("a second value, or the same one again, gets its full time", () => {
  for (const second of ["b", "a"]) {
    const f = fake();
    f.show("a");
    f.advance(1000);
    f.show(second);
    assert.equal(f.timers(), 1);
    f.advance(1000);
    assert.equal(f.shown.value, second);
    f.advance(500);
    assert.equal(f.shown.value, null);
  }
});

test("nothing is set and no timer is left after disposing", () => {
  const f = fake();
  f.show("a");
  f.dispose();
  assert.equal(f.timers(), 0);
  f.show("late");
  assert.equal(f.shown.value, "a");
  assert.equal(f.timers(), 0);
});
