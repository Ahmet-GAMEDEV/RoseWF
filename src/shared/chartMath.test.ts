import assert from "node:assert/strict";
import { test } from "node:test";
import {
  computeChartStats, dayPositions, movingAverage, nearestIndex, percentile, priceDomain, spreadLabels, supportResistance,
  type ChartPoint,
} from "./chartMath.ts";

const points = (...prices: number[]): ChartPoint[] =>
  prices.map((price, i) => ({ date: `2026-12-${String(i + 1).padStart(2, "0")}`, price, volume: i + 1 }));

test("a moving average starts once its window is full", () => {
  assert.deepEqual(movingAverage([1, 2, 3, 4], 2), [null, 1.5, 2.5, 3.5]);
  assert.deepEqual(movingAverage([1, 2], 3), [null, null]);
  assert.deepEqual(movingAverage([], 3), []);
  // A window that makes no sense is one day.
  for (const window of [1, 0, -4, NaN]) assert.deepEqual(movingAverage([5, 7], window), [5, 7]);
});

test("percentiles interpolate as the backend's do", () => {
  const sorted = [10, 20, 30, 40, 50, 60];
  assert.deepEqual([0, 0.2, 0.5, 0.8, 1].map(p => percentile(sorted, p)), [10, 20, 35, 50, 60]);
  assert.deepEqual([percentile([7], 0.2), percentile([], 0.5), percentile(sorted, 9)], [7, 0, 60]);
});

test("support and resistance do not need sorted prices and leave them alone", () => {
  const prices = [60, 10, 50, 20, 40, 30];
  assert.deepEqual(supportResistance(prices), { support: 20, resistance: 50, min: 10, max: 60 });
  assert.equal(prices[0], 60);
  assert.deepEqual(supportResistance([]), { support: 0, resistance: 0, min: 0, max: 0 });
});

test("chart stats sum up the points", () => {
  const stats = computeChartStats(points(100, 80, 120, 150), 2);
  assert.deepEqual([stats.min, stats.max, stats.last, stats.changePct, stats.maxVolume], [80, 150, 150, 50, 4]);
  assert.deepEqual(stats.sma, [null, 90, 100, 135]);
  assert.equal(computeChartStats(points(1, 2, 3)).maWindow, 3);
  assert.equal(computeChartStats(points(...Array(14).fill(5))).maWindow, 7);
  const none = computeChartStats([]);
  assert.deepEqual([none.min, none.max, none.last, none.changePct, none.maxVolume, none.sma], [0, 0, 0, 0, 0, []]);
});

test("days without sales leave a gap, unreadable dates are spread evenly", () => {
  // Over the end of a month: the 31st, then the 2nd.
  assert.deepEqual(dayPositions(["2026-12-31", "2027-01-02"]).positions, [0.5 / 3, 2.5 / 3]);
  assert.deepEqual(dayPositions(["?", "?"]), { positions: [0.25, 0.75], dayWidth: 0.5 });
  assert.deepEqual(dayPositions([]).positions, []);
});

test("the pointer picks the nearest day", () => {
  assert.deepEqual([-1, 0.2, 0.45, 2].map(x => nearestIndex([0.1, 0.4, 0.9], x)), [0, 0, 1, 2]);
  assert.equal(nearestIndex([], 0.5), -1);
});

test("live prices widen the axis, but an absurd one cannot flatten it", () => {
  const plain = priceDomain(100, 200);
  assert.ok(plain.low < 100 && plain.high > 200);
  assert.ok(priceDomain(100, 200, [230]).high > 230);
  assert.ok(priceDomain(100, 200, [9999, 1]).high < 260);
  const flat = priceDomain(5, 5);
  assert.ok(flat.low < 5 && flat.high > 5);
  assert.ok(priceDomain(1, 1).low >= 0);
});

test("labels are moved apart and stay inside", () => {
  assert.deepEqual(spreadLabels([50, 10], 10, 100), [50, 10]);
  assert.deepEqual(spreadLabels([20, 20, 22], 10, 100), [20, 30, 40]);
  assert.deepEqual(spreadLabels([98, 99], 10, 100), [90, 100]);
});
