import assert from "node:assert/strict";
import { test } from "node:test";
import { createRequestCache } from "./requestCache.ts";

/** A cache of two answers for 60 ms, with a clock, timers and answers under the test's control. */
function setup() {
  let time = 0;
  const timers: { at: number; run: () => void }[] = [];
  const calls: { key: string; answer: (value: string) => void; fail: (reason: Error) => void }[] = [];
  const get = createRequestCache<string>({
    load: key => new Promise((answer, fail) => { calls.push({ key, answer, fail }); }),
    freshMs: 60, max: 2, now: () => time, later: (run, ms) => { timers.push({ at: time + ms, run }); },
  });
  return {
    get, calls,
    pass: (ms: number, runTimers = true) => {
      time += ms;
      if (runTimers) for (const timer of timers.splice(0)) timer.at <= time ? timer.run() : timers.push(timer);
    },
    /** Asks for a new key and has it answered. */
    fetch: async (key: string) => {
      const request = get(key);
      calls.at(-1)!.answer(key);
      await request;
    },
  };
}

test("a request is shared while it waits and while its answer is fresh", async () => {
  const { get, calls, pass } = setup();
  const first = get("soma");
  // However long it takes: the minute starts with the answer.
  pass(500);
  assert.equal(get("soma"), first);
  calls[0].answer("a");
  assert.equal(await first, "a");
  pass(59);
  assert.equal(get("soma"), first);
  pass(1);
  assert.notEqual(get("soma"), first);
  assert.equal(calls.length, 2);
});

test("an old answer is not used even if its timer is late", async () => {
  const { get, calls, pass, fetch } = setup();
  await fetch("soma");
  pass(1000, false);
  const second = get("soma");
  assert.equal(calls.length, 2);
  calls[1].answer("b");
  assert.equal(await second, "b");
  // The late timer of the first answer leaves the second one alone.
  pass(0);
  assert.equal(get("soma"), second);
});

test("only the newest answers are kept, and never at the cost of a waiting request", async () => {
  const { get, calls, fetch } = setup();
  const waiting = get("nukor");
  for (const key of ["a", "b", "c"]) await fetch(key);
  assert.equal(calls.length, 4);
  get("b");
  get("c");
  assert.equal(get("nukor"), waiting);
  assert.equal(calls.length, 4);
  get("a");
  assert.equal(calls.length, 5, "the oldest answer was let go");
});

test("a failure is not remembered", async () => {
  const { get, calls } = setup();
  const failed = get("soma");
  calls[0].fail(new Error("429"));
  await assert.rejects(failed, /429/);
  const retry = get("soma");
  assert.notEqual(retry, failed);
  calls[1].answer("ok");
  assert.equal(await retry, "ok");
});

test("answers are let go when their time is up, without another request", async () => {
  const released: (() => void)[] = [];
  let time = 0;
  const get = createRequestCache<object>({
    load: async () => ({}), freshMs: 60, max: 2, now: () => time, later: run => { released.push(run); },
  });
  const first = get("soma");
  await first;
  assert.equal(released.length, 1);
  released[0]();
  // The clock still stands: only the timer can have emptied the cache.
  assert.notEqual(get("soma"), first);
});
