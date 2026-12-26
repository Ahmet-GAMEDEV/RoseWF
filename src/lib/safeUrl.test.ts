import assert from "node:assert/strict";
import { test } from "node:test";
import { safeImageUrl } from "./safeUrl.ts";

test("accepts pictures from warframe.market and the warframestat CDN over HTTPS", () => {
  for (const url of [
    "https://warframe.market/static/assets/items/images/en/thumbs/flow.png",
    "https://cdn.warframestat.us/img/flow.png",
  ]) {
    assert.equal(safeImageUrl(url), url);
  }
});

test("rejects other schemes, other hosts and look-alikes", () => {
  for (const url of [
    "javascript:alert(1)",
    "data:image/svg+xml,<svg/>",
    "http://warframe.market/a.png",
    "http://cdn.warframestat.us/img/a.png",
    "https://example.com/a.png",
    "https://warframe.market.example.com/a.png",
    "https://warframe.market@example.com/a.png",
    "//example.com/a.png",
    "/a.png",
    "",
  ]) {
    assert.equal(safeImageUrl(url), undefined, url);
  }
  assert.equal(safeImageUrl(undefined), undefined);
  assert.equal(safeImageUrl(null), undefined);
});
