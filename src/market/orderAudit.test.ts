import assert from "node:assert/strict";
import { test } from "node:test";
import {
  afterReprice, auditStatusMeta, bundleSize, isCurrentAudit, needVisibility, summarizeAudit, targetPriceForMode, unitPrice,
} from "./orderAudit.ts";
import type { AuditStatus, OrderAuditItem } from "./orderAudit.ts";

const item = (over: Partial<OrderAuditItem> = {}): OrderAuditItem => ({
  orderId: "o1", slug: "ash_prime_set", orderType: "sell", myPrice: 50, myQuantity: 1, rank: null, subtype: null,
  bestCompetitor: 45, secondCompetitor: 47, competitorCount: 2, status: "undercut", suggestedPrice: 44, delta: 5, ...over,
});

test("a bulk visibility change leaves alone what already is that way", () => {
  const shown = { id: "a", visible: true }, hidden = { id: "b", visible: false };
  assert.deepEqual(needVisibility([shown, hidden], true), [hidden]);
  assert.deepEqual(needVisibility([shown, hidden], false), [shown]);
  assert.deepEqual(needVisibility([shown], true), []);
});

test("an undercut sell order beats or matches the cheapest seller", () => {
  assert.equal(targetPriceForMode(item(), "beatBy1"), 44);
  assert.equal(targetPriceForMode(item(), "matchBest"), 45);
});

test("a sell price never goes below 1", () => {
  assert.equal(targetPriceForMode(item({ bestCompetitor: 1 }), "beatBy1"), 1);
  assert.equal(targetPriceForMode(item({ bestCompetitor: 1 }), "matchBest"), 1);
  assert.equal(targetPriceForMode(item({ bestCompetitor: 0 }), "matchBest"), 1);
  assert.equal(targetPriceForMode(item({ bestCompetitor: 1, myPrice: 1 }), "beatBy1"), null);
});

test("an underpriced sell order is raised, never lowered", () => {
  const cheap = item({ status: "underpriced", myPrice: 20 });
  assert.equal(targetPriceForMode(cheap, "beatBy1"), 44);
  assert.equal(targetPriceForMode(cheap, "matchBest"), 45);
  assert.equal(targetPriceForMode(item({ status: "underpriced", myPrice: 45 }), "beatBy1"), null);
});

test("buy orders go one above or match the highest buyer", () => {
  const outbid = item({ orderType: "buy", myPrice: 30, bestCompetitor: 35 });
  assert.equal(targetPriceForMode(outbid, "beatBy1"), 36);
  assert.equal(targetPriceForMode(outbid, "matchBest"), 35);
  const tooHigh = item({ orderType: "buy", status: "underpriced", myPrice: 60, bestCompetitor: 35 });
  assert.equal(targetPriceForMode(tooHigh, "beatBy1"), 36);
  assert.equal(targetPriceForMode(item({ orderType: "buy", bestCompetitor: 0 }), "matchBest"), 1);
});

test("a target equal to the current price is no update", () => {
  assert.equal(targetPriceForMode(item({ myPrice: 44 }), "beatBy1"), null);
  assert.equal(targetPriceForMode(item({ myPrice: 45 }), "matchBest"), null);
  assert.equal(targetPriceForMode(item({ orderType: "buy", myPrice: 46 }), "beatBy1"), null);
  assert.equal(targetPriceForMode(item({ orderType: "buy", myPrice: 45 }), "matchBest"), null);
});

test("orders in good standing or without a competitor have no target", () => {
  for (const mode of ["beatBy1", "matchBest"] as const) {
    assert.equal(targetPriceForMode(item({ status: "best" }), mode), null);
    assert.equal(targetPriceForMode(item({ status: "noCompetition" }), mode), null);
    assert.equal(targetPriceForMode(item({ bestCompetitor: null }), mode), null);
  }
});

test("bundles are priced per unit, rounded like the backend does", () => {
  assert.equal(bundleSize({}), 1);
  assert.equal(bundleSize({ perTrade: 0 }), 1);
  assert.equal(unitPrice({ platinum: 50 }), 50);
  // The same cases as `bundles_are_compared_by_unit_price` in wfm.rs.
  for (const [platinum, perTrade, unit] of [[31, 6, 5], [33, 6, 6], [1, 6, 1], [7, 0, 7]]) {
    assert.equal(unitPrice({ platinum, perTrade }), unit);
  }
});

test("an audit no longer counts once the order was hidden or repriced", () => {
  assert.ok(isCurrentAudit(item(), { platinum: 50, visible: true }));
  assert.ok(isCurrentAudit(item({ myPrice: 5 }), { platinum: 30, perTrade: 6, visible: true }));
  assert.ok(!isCurrentAudit(item(), { platinum: 50, visible: false }));
  assert.ok(!isCurrentAudit(item(), { platinum: 49, visible: true }));
});

test("a repriced order needs no further update", () => {
  for (const mode of ["beatBy1", "matchBest"] as const) {
    const done = afterReprice(item(), targetPriceForMode(item(), mode)!);
    assert.equal(done.status, "best");
    assert.equal(targetPriceForMode(done, mode), null);
    assert.ok(isCurrentAudit(done, { platinum: mode === "beatBy1" ? 44 : 45, visible: true }));
  }
});

test("the summary counts each status and what can be acted on", () => {
  assert.deepEqual(summarizeAudit([]), { undercut: 0, underpriced: 0, best: 0, noCompetition: 0, actionable: 0 });
  const statuses: AuditStatus[] = ["undercut", "undercut", "underpriced", "best", "noCompetition"];
  assert.deepEqual(summarizeAudit(statuses.map(status => item({ status }))), {
    undercut: 2, underpriced: 1, best: 1, noCompetition: 1, actionable: 3,
  });
});

test("status labels follow the order side", () => {
  assert.equal(auditStatusMeta("undercut").label, "Undercut");
  assert.equal(auditStatusMeta("undercut", "buy").label, "Outbid");
  assert.equal(auditStatusMeta("underpriced").label, "Underpriced");
  assert.equal(auditStatusMeta("underpriced", "buy").label, "Overpaying");
  assert.equal(auditStatusMeta("best").label, "Best price");
  assert.equal(auditStatusMeta("noCompetition").label, "No competition");
  assert.notEqual(auditStatusMeta("undercut").hint, auditStatusMeta("undercut", "buy").hint);
  for (const status of ["undercut", "underpriced", "best", "noCompetition"] as const) {
    assert.match(auditStatusMeta(status).tone, /^text-/);
    assert.ok(auditStatusMeta(status).hint);
  }
});
