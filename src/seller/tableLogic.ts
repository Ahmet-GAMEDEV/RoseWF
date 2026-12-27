// Filtering and ordering of the seller tables: no React, so `node --test` can load it.

export type Sort = { column: string; descending: boolean } | null;
/** What one table is filtered and sorted by. `kind` is "" for all categories. */
export type View = { query: string; kind: string; sort: Sort };
export const PLAIN_VIEW: View = { query: "", kind: "", sort: null };

/** Missing values (`null`) go last in both directions. */
export type Columns<T> = Record<string, (row: T) => string | number | null>;

// A Turkish keyboard types a dotted capital (U+0130, which lowercases to two code points)
// and a dotless small letter (U+0131, which never matches "i"): both become "i".
export const fold = (text: string) => text.replace(/[\u0130\u0131]/g, "i").toLowerCase();

/** Without a chosen column the rows keep the order the backend gave them. */
export function filterAndSort<T>(rows: T[], view: View, texts: (row: T) => string[], columns: Columns<T>, kind?: (row: T) => string): T[] {
  const query = fold(view.query.trim());
  const found = rows.filter(row =>
    (!view.kind || kind?.(row) === view.kind) && (!query || texts(row).some(t => fold(t).includes(query))));
  const value = view.sort && columns[view.sort.column];
  if (!value) return found;
  const sign = view.sort!.descending ? -1 : 1;
  return found.sort((a, b) => {
    const x = value(a), y = value(b);
    if (x == null || y == null) return Number(x == null) - Number(y == null);
    return sign * (typeof x === "string" ? x.localeCompare(String(y), "en") : x - Number(y));
  });
}
