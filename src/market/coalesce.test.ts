import assert from "node:assert/strict";
import { test } from "node:test";
import { coalesce } from "./coalesce.ts";

/** A task that finishes only when told to. */
function manualTask() {
  const pending: { resolve: () => void; reject: (e: Error) => void }[] = [];
  let started = 0;
  const task = () => {
    started++;
    return new Promise<void>((resolve, reject) => pending.push({ resolve, reject }));
  };
  return { task, pending, started: () => started };
}

const settle = () => new Promise(resolve => setImmediate(resolve));

test("calls during a run collapse into one trailing run", async () => {
  const { task, pending, started } = manualTask();
  const load = coalesce(task);
  const first = load();
  const second = load();
  const third = load();
  assert.equal(started(), 1);
  assert.equal(second, first);
  assert.equal(third, first);

  pending[0].resolve();
  await settle();
  assert.equal(started(), 2);
  pending[1].resolve();
  await first;
  assert.equal(started(), 2);
});

test("a later call starts a new run", async () => {
  const { task, pending, started } = manualTask();
  const load = coalesce(task);
  const first = load();
  pending[0].resolve();
  await first;
  const second = load();
  assert.equal(started(), 2);
  pending[1].resolve();
  await second;
});

test("a failed run does not block the next one", async () => {
  const { task, pending, started } = manualTask();
  const load = coalesce(task);
  const failed = load();
  pending[0].reject(new Error("offline"));
  await assert.rejects(failed, /offline/);
  const next = load();
  assert.equal(started(), 2);
  pending[1].resolve();
  await next;
});
