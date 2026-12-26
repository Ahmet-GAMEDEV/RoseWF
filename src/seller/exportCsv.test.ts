import assert from "node:assert/strict";
import { test } from "node:test";
import { planToCsv, salesToCsv } from "./exportCsv.ts";
import type { Plan, Sale, SellLine } from "./types.ts";

const SALES_HEAD = "\uFEFFTarih (UTC),Tür,Oyuncu,Eşyalar,Net Platin\r\n";
const PLAN_HEAD = "\uFEFFDurum,Ad,Tür,Adet,Fiyat (p),Toplam (p),Haftalık Hacim,Trend (%)\r\n";

const sale = (over: Partial<Sale> = {}): Sale =>
  ({ at: "2026-12-25T13:05:09.123+03:00", player: "Tenno", items: ["Flow"], platinum: 20, ...over });
const row = (over: Partial<Sale> = {}) => salesToCsv([sale(over)]).slice(SALES_HEAD.length);

test("an empty list is a BOM and the headers", () => {
  assert.equal(salesToCsv([]), SALES_HEAD);
  assert.equal(planToCsv({ sell: [], waiting: [] } as unknown as Plan), PLAN_HEAD);
});

test("a sale is one row with its time in UTC", () => {
  assert.equal(row(), "2026-12-25 10:05:09,Satış,Tenno,Flow,20\r\n");
  assert.equal(row({ at: "soon" }), "soon,Satış,Tenno,Flow,20\r\n");
});

test("commas, quotes and line breaks are quoted", () => {
  assert.equal(row({ player: 'a,"b"', items: ["x\ny", "z"] }), '2026-12-25 10:05:09,Satış,"a,""b""","x\ny; z",20\r\n');
});

test("text that would run as a formula is defused", () => {
  for (const start of ["=", "+", "-", "@", "\t"]) {
    assert.equal(row({ player: `${start}1` }), `2026-12-25 10:05:09,Satış,'${start}1,Flow,20\r\n`);
  }
  assert.equal(row({ player: "\rx" }), `2026-12-25 10:05:09,Satış,"'\rx",Flow,20\r\n`);
  assert.equal(row({ items: ['=HYPERLINK("a","b")'] }), `2026-12-25 10:05:09,Satış,Tenno,"'=HYPERLINK(""a"",""b"")",20\r\n`);
});

test("negative platinum stays a number", () => {
  assert.equal(row({ platinum: -15, items: [] }), "2026-12-25 10:05:09,Alış,Tenno,,-15\r\n");
  assert.equal(row({ platinum: 0 }), "2026-12-25 10:05:09,Takas,Tenno,Flow,0\r\n");
});

const line = (over: Partial<SellLine> = {}): SellLine => ({
  key: "k", slug: "s", name: "Flow", kind: "mod", rank: null, subtype: null, quantity: 3, price: 10, value: 10,
  weekly: 41.6, trendPct: -12.4, trend: "falling", marginNote: null, reason: "", buyer: null, ...over,
});

test("the plan lists what is for sale, then what waits", () => {
  const plan = {
    sell: [line({ rank: 0 })],
    waiting: [line({ name: "Axi A1 Relic", kind: "relic", subtype: "radiant", quantity: 1 })],
  } as unknown as Plan;
  assert.equal(planToCsv(plan), PLAN_HEAD
    + "Satılacak,Flow (seviye 0),Mod,3,10,30,42,-12\r\n"
    + "Sırada,Axi A1 Relic (radiant),Relic,1,10,10,42,-12\r\n");
});
