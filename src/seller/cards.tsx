import type { ReactNode } from "react";

/** One headline number. `tone` colours the value only. */
export function Kpi({ label, value, note, tone = "text-foreground", title }: {
  label: string; value: ReactNode; note?: ReactNode; tone?: string; title?: string;
}) {
  return (
    <div className="orokin-card min-w-0 p-3" title={title}>
      <div className="orokin-eyebrow">{label}</div>
      <div className={`mt-1 truncate text-22 font-bold leading-1.25 ${tone}`}>{value}</div>
      {note && <div className="mt-0.5 truncate text-11 text-muted">{note}</div>}
    </div>
  );
}

export function Panel({ title, hint, children, className = "" }: {
  title: string; hint?: string; children: ReactNode; className?: string;
}) {
  return (
    <section className={`orokin-card min-w-0 p-3 ${className}`}>
      <header className="mb-2 flex flex-wrap items-baseline gap-x-2">
        <h2 className="text-13 font-bold text-orokin-bright">{title}</h2>
        {hint && <span className="text-11 text-muted">{hint}</span>}
      </header>
      {children}
    </section>
  );
}

export const Empty = ({ children }: { children: ReactNode }) => <p className="p-4 text-center text-12 text-muted">{children}</p>;
