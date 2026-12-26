import { useEffect, useMemo, useRef, useState } from "react";

export const BTN = "cursor-pointer rounded-6 border border-border bg-white/4 px-2.5 py-1 text-12 text-foreground transition-colors hover:border-orokin/50 hover:bg-white/10 disabled:cursor-default disabled:border-border disabled:opacity-50";
export const TH = "sticky top-0 z-10 bg-surface-raised px-2 py-1.5 text-left text-11 font-semibold text-muted shadow-[inset_0_-1px_0_var(--color-border)]";
export const NUM = "text-right tabular-nums";

export type Sort = { column: string; descending: boolean } | null;
/** What one table is filtered and sorted by. `kind` is "" for all categories. */
export type View = { query: string; kind: string; sort: Sort };
export const PLAIN_VIEW: View = { query: "", kind: "", sort: null };

/** Missing values (`null`) go last in both directions. */
export type Columns<T> = Record<string, (row: T) => string | number | null>;

// "İ" lowercases to two code points and "ı" never matches "i", so both become "i".
const fold = (text: string) => text.replace(/[İı]/g, "i").toLowerCase();

/** Without a chosen column the rows keep the order the backend gave them. */
export function useRows<T>(rows: T[], view: View, texts: (row: T) => string[], columns: Columns<T>, kind?: (row: T) => string): T[] {
  return useMemo(() => {
    const query = fold(view.query.trim());
    const found = rows.filter(row =>
      (!view.kind || kind?.(row) === view.kind) && (!query || texts(row).some(t => fold(t).includes(query))));
    const value = view.sort && columns[view.sort.column];
    if (!value) return found;
    const sign = view.sort!.descending ? -1 : 1;
    return found.sort((a, b) => {
      const x = value(a), y = value(b);
      if (x == null || y == null) return Number(x == null) - Number(y == null);
      return sign * (typeof x === "string" ? x.localeCompare(String(y), "tr") : x - Number(y));
    });
    // `texts`, `columns` and `kind` are constants of the caller.
  }, [rows, view]);
}

/** Click: ascending, again: descending, a third time: the original order. */
export function SortHeader({ column, label, view, onChange, numeric, title }: {
  column: string; label: string; view: View; onChange: (v: View) => void; numeric?: boolean; title?: string;
}) {
  const active = view.sort?.column === column ? view.sort : null;
  const next: Sort = !active ? { column, descending: false } : active.descending ? null : { column, descending: true };
  return (
    <th className={`${TH} ${numeric ? NUM : ""}`} title={title}
      aria-sort={active ? (active.descending ? "descending" : "ascending") : undefined}>
      <button className="cursor-pointer font-semibold hover:text-foreground" onClick={() => onChange({ ...view, sort: next })}>
        {label}{active && (active.descending ? " ▼" : " ▲")}
      </button>
    </th>
  );
}

export function Toolbar({ view, onChange, kinds, children }: {
  view: View; onChange: (v: View) => void; kinds?: Record<string, string>; children?: React.ReactNode;
}) {
  return (
    <div className="flex flex-wrap items-center gap-2 border-b border-border/40 px-2 py-1.5">
      <div className="flex items-center gap-1">
        <input type="text" value={view.query} placeholder="Ara…" aria-label="Ara"
          onChange={e => onChange({ ...view, query: e.target.value })}
          className="w-44 rounded-6 border border-border bg-background px-2 py-1 text-12 text-foreground outline-none focus:border-orokin/60" />
        {view.query && (
          <button className={BTN} aria-label="Aramayı temizle" title="Aramayı temizle" onClick={() => onChange({ ...view, query: "" })}>×</button>
        )}
      </div>
      {kinds && (
        <select value={view.kind} aria-label="Kategori" onChange={e => onChange({ ...view, kind: e.target.value })}
          className="cursor-pointer rounded-5 border border-border bg-background px-2 py-1 text-12 text-foreground">
          <option value="">Tümü</option>
          {Object.entries(kinds).map(([id, label]) => <option key={id} value={id}>{label}</option>)}
        </select>
      )}
      {children}
    </div>
  );
}

/** Puts `text` on the clipboard and says for a moment how that went. */
export function CopyButton({ text, label, title, disabled }: { text: string; label: string; title?: string; disabled?: boolean }) {
  const [result, setResult] = useState<"Kopyalandı" | "Kopyalanamadı" | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const show = (next: typeof result) => {
    clearTimeout(timer.current);
    setResult(next);
    timer.current = setTimeout(() => setResult(null), 1500);
  };
  return (
    <button className={BTN} title={title ?? text} disabled={disabled}
      onClick={() => navigator.clipboard.writeText(text).then(() => show("Kopyalandı"), () => show("Kopyalanamadı"))}>
      {result ?? label}
    </button>
  );
}
