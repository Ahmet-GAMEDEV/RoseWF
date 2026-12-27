import assert from "node:assert/strict";
import { test } from "node:test";
import { DEFAULT_QUICK_PHRASES, formatQuickPhrase, MAX_QUICK_PHRASES, parseQuickPhrases } from "./quickPhrases.ts";

test("the player's name fills every placeholder", () => {
  assert.equal(formatQuickPhrase(DEFAULT_QUICK_PHRASES[0].template, "Tenno"), "/w Tenno Hi! Inviting you to my dojo now.");
  assert.equal(formatQuickPhrase("/w {player} Ty {player}!", " Tenno "), "/w Tenno Ty Tenno!");
  assert.equal(formatQuickPhrase("/w {player} hi", "a$&b"), "/w a$&b hi");
});

test("without a player the whisper prefix goes away", () => {
  for (const player of [null, undefined, "", "  \n "]) {
    assert.equal(formatQuickPhrase("/w {player} Ty, have a great day!", player), "Ty, have a great day!");
  }
  assert.equal(formatQuickPhrase("/W {PLAYER} Hi", null), "Hi");
  assert.equal(formatQuickPhrase("/w {player} Ty {player}, bye {player}", null), "Ty, bye");
  assert.equal(formatQuickPhrase("{player}, dojo?", null), "dojo?");
  assert.equal(formatQuickPhrase("/w {player}", null), "");
});

test("line breaks never reach the chat line", () => {
  assert.equal(formatQuickPhrase("/w {player}\r\nHi!\n/trade", "Ten\nno"), "/w Ten no Hi! /trade");
  assert.equal(formatQuickPhrase("/w {player}\nHi!", null), "Hi!");
});

test("missing or broken storage gives a copy of the defaults", () => {
  const empty = JSON.stringify([{ id: "a", label: " ", template: "x" }, { id: "b", label: "x", template: "\n" }]);
  for (const raw of [null, "", "{oops", "null", "{}", "[]", "[null, 1]", empty]) {
    assert.deepEqual(parseQuickPhrases(raw), DEFAULT_QUICK_PHRASES);
  }
  parseQuickPhrases(null)[0].label = "changed";
  assert.equal(DEFAULT_QUICK_PHRASES[0].label, "Dojo");
});

test("saved phrases are cleaned and unusable ones dropped", () => {
  const raw = JSON.stringify([
    { id: "a", label: " Say\nhi ", template: "/w {player}\nHi" },
    { id: "b", label: "", template: "Hi" },
    { id: "c", label: "No template" },
  ]);
  assert.deepEqual(parseQuickPhrases(raw), [{ id: "a", label: "Say hi", template: "/w {player} Hi" }]);
});

test("missing and repeated ids become unique", () => {
  const phrase = { label: "x", template: "y" };
  const raw = JSON.stringify([{ ...phrase, id: "a" }, { ...phrase, id: "a" }, phrase, { ...phrase, id: "phrase-1" }]);
  const ids = parseQuickPhrases(raw).map(p => p.id);
  assert.equal(ids.length, 4);
  assert.equal(new Set(ids).size, 4);
});

test("the limit counts only usable phrases", () => {
  const many = Array.from({ length: MAX_QUICK_PHRASES + 5 }, (_, i) => ({ id: `p${i}`, label: `L${i}`, template: "hi" }));
  const parsed = parseQuickPhrases(JSON.stringify([{ id: "bad", label: "", template: "" }, ...many]));
  assert.equal(parsed.length, 12);
  assert.equal(parsed[0].id, "p0");
  assert.equal(parsed.at(-1)?.id, "p11");
});
