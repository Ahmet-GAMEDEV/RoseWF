// The live warframe.market riven auctions of one weapon. Read-only: the only
// thing it does besides showing them is putting a whisper on the clipboard.
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { BTN, CopyButton } from "../seller/tableTools";
import { formatPlat, rivenWhisper } from "./helpers";
import type { LiveRivenAuction } from "./types";

const FRESH_MS = 60_000;
/** One request per weapon and minute: the backend allows only 10 a minute. */
const cache = new Map<string, { at: number; request: Promise<LiveRivenAuction[]> }>();

function loadAuctions(slug: string): Promise<LiveRivenAuction[]> {
  for (const [key, entry] of cache) if (Date.now() - entry.at >= FRESH_MS) cache.delete(key);
  const hit = cache.get(slug);
  if (hit) return hit.request;
  // `at` stays in the future while the request waits for its turn.
  const entry = { at: Infinity, request: invoke<LiveRivenAuction[]>("wfm_search_riven_auctions", { weaponUrlName: slug }) };
  cache.set(slug, entry);
  entry.request.then(() => { entry.at = Date.now(); }, () => { cache.delete(slug); });
  return entry.request;
}

const STATUS: Record<string, { label: string; tone: string }> = {
  ingame: { label: "Oyunda", tone: "text-success" },
  online: { label: "Çevrimiçi", tone: "text-info" },
};
const OFFLINE = { label: "Çevrimdışı", tone: "text-inactive" };

/** Give it `key={slug}`: the state is that of one weapon. */
export function LiveRivens({ slug, weapon }: { slug: string; weapon: string }) {
  const [list, setList] = useState<LiveRivenAuction[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let open = true;
    setError(null);
    loadAuctions(slug).then(
      found => { if (open) setList(found); },
      e => { if (open) setError(String(e)); },
    );
    return () => { open = false; };
  }, [slug, attempt]);

  return (
    <div className="rounded-6 border border-void-teal/30 bg-background/70 p-2">
      <div className="mb-1 text-11 text-muted">
        <span className="font-bold text-void-teal">{weapon}</span> · canlı hemen-al ilanları, en ucuz önce (en fazla 25)
      </div>
      {error ? (
        <div className="flex flex-wrap items-center gap-2 text-12 text-danger">
          {error}
          <button className={BTN} onClick={() => setAttempt(a => a + 1)}>Tekrar dene</button>
        </div>
      ) : !list ? (
        <div className="text-12 text-muted">İlanlar alınıyor… Art arda aramada hız sınırı nedeniyle bir dakikaya kadar bekleyebilir.</div>
      ) : list.length === 0 ? (
        <div className="text-12 text-muted">Şu an açık hemen-al ilanı yok.</div>
      ) : (
        <ul className="max-h-72 overflow-y-auto">
          {list.map(a => {
            const status = STATUS[a.owner_status ?? ""] ?? OFFLINE;
            const whisper = rivenWhisper(weapon, a);
            return (
              <li key={a.id} className="flex flex-wrap items-center gap-x-3 gap-y-1 border-t border-border/40 py-1 text-12">
                <span className="w-16 font-bold text-price-platinum tabular-nums">{formatPlat(a.buyout_price)}</span>
                <span className="min-w-40 flex-1">
                  <span className="font-semibold">{a.name ?? "?"}</span>
                  <span className="ml-2 text-11 text-muted">
                    {a.rerolls ?? 0} roll · seviye {a.mod_rank ?? 0} · MR {a.mastery_level ?? "?"}{a.polarity && ` · ${a.polarity}`}
                  </span>
                  <span className="flex flex-wrap gap-x-2 text-11">
                    {a.attributes?.map((s, i) => (
                      <span key={i} className={s.positive ? "text-riven-buff" : "text-danger"}>
                        {s.value > 0 ? "+" : ""}{s.value} {s.url_name.replace(/_/g, " ")}
                      </span>
                    ))}
                  </span>
                </span>
                <span className="max-w-32 truncate text-11" title={a.owner_name ?? undefined}>{a.owner_name ?? "?"}</span>
                <span className={`orokin-badge ${status.tone}`}>{status.label}</span>
                <CopyButton text={whisper} label="/w kopyala" disabled={!whisper} />
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
