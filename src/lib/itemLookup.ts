// Finding items in warframe.market's list. It has thousands of entries and is
// asked on a click or a key press, so it is walked rather than indexed in memory.
import { fold } from "../seller/tableLogic.ts";
import type { WfmItem } from "../types/market";

export function findItemByName(items: readonly WfmItem[], name: string): WfmItem | undefined {
  const wanted = name.toLowerCase();
  return items.find(i => i.item_name.toLowerCase() === wanted);
}

/** The first `max` items with `query` in their name, whichever Turkish "i" was typed. */
export function searchItems(items: readonly WfmItem[], query: string, max: number): WfmItem[] {
  const wanted = fold(query.trim());
  const found: WfmItem[] = [];
  if (wanted.length < 2) return found;
  for (const item of items) {
    if (found.length === max) break;
    if (fold(item.item_name).includes(wanted)) found.push(item);
  }
  return found;
}
