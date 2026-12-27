// Types and pure helpers of the Prime Resurgence and Lich/Sister template: no
// JSX, so `node --test` can load them. The snake_case shapes are the backend's.
import { cleanSingleLine } from "../seller/format.ts";
import { fold } from "../seller/tableLogic.ts";

// ─── Varzia ───────────────────────────────────────────────────────────────────

export interface VarziaRelicRow {
  name: string;
  slug: string;
  aya_cost: number;
  solo_intact_ev: number;
  radshare_ev: number;
  sealed_intact_price: number | null;
  plat_per_aya_radshare: number;
  plat_per_aya_sealed: number | null;
  top_reward: string | null;
  top_reward_slug: string | null;
  top_reward_price: number | null;
  owned_total: number;
}

export interface VarziaSetRow {
  name: string;
  slug: string;
  median: number;
  daily_volume: number;
  change_30d_pct: number | null;
  ending_soon: boolean;
}

export interface VarziaReport {
  active: boolean;
  expiry: string | null;
  days_left: number | null;
  ending_soon: boolean;
  relics: VarziaRelicRow[];
  featured_sets: VarziaSetRow[];
}

export type VarziaSort = "radshareAya" | "sealedAya" | "radshareEv" | "topReward" | "owned";

export type VarziaFilter = { query: string; sortBy: VarziaSort };

const VARZIA_KEYS: Record<VarziaSort, (row: VarziaRelicRow) => number | null> = {
  radshareAya: r => r.plat_per_aya_radshare,
  sealedAya: r => r.plat_per_aya_sealed,
  radshareEv: r => r.radshare_ev,
  topReward: r => r.top_reward_price,
  owned: r => r.owned_total,
};

/** Matches the relic or its best reward. Highest first, rows without the value last. */
export function filterVarziaRelics(rows: VarziaRelicRow[], { query, sortBy }: VarziaFilter): VarziaRelicRow[] {
  const wanted = fold(query.trim());
  const key = VARZIA_KEYS[sortBy];
  return rows
    .filter(r => !wanted || fold(r.name).includes(wanted) || fold(r.top_reward ?? "").includes(wanted))
    // Not -Infinity: two missing values would subtract to NaN and skip the name.
    .sort((a, b) => (key(b) ?? -1) - (key(a) ?? -1) || a.name.localeCompare(b.name, "tr", { numeric: true }));
}

export type VarziaSummary = {
  /** The most platinum per Aya; `null` when no relic has a price. */
  bestRadshare: VarziaRelicRow | null;
  bestSealed: VarziaRelicRow | null;
  totalOwned: number;
};

export function summarizeVarzia(rows: VarziaRelicRow[]): VarziaSummary {
  const radshare = filterVarziaRelics(rows, { query: "", sortBy: "radshareAya" })[0];
  const sealed = filterVarziaRelics(rows, { query: "", sortBy: "sealedAya" })[0];
  return {
    bestRadshare: radshare?.plat_per_aya_radshare > 0 ? radshare : null,
    bestSealed: (sealed?.plat_per_aya_sealed ?? 0) > 0 ? sealed : null,
    totalOwned: rows.reduce((sum, r) => sum + r.owned_total, 0),
  };
}

/** As `VARZIA_ENDING_DAYS` in intel.rs. */
const ENDING_DAYS = 7;

export type VarziaTime = { active: boolean; daysLeft: number | null; endingSoon: boolean };

/** What the report says of the rotation is from when it was made; the guide may stay open for days after that. */
export function varziaTime(
  { active, expiry, days_left, ending_soon }: Pick<VarziaReport, "active" | "expiry" | "days_left" | "ending_soon">, nowMs: number,
): VarziaTime {
  const end = expiry == null ? NaN : Date.parse(expiry);
  if (!Number.isFinite(end)) return { active, daysLeft: days_left, endingSoon: ending_soon };
  const daysLeft = (end - nowMs) / 86_400_000;
  const open = active && daysLeft > 0;
  return { active: open, daysLeft, endingSoon: open && daysLeft <= ENDING_DAYS };
}

/** "4 gün 12 sa", "12 sa" on the last day, "—" when unknown or over. */
export function formatDaysLeft(days: number | null): string {
  if (days == null || !Number.isFinite(days) || days <= 0) return "—";
  // Rounded down, so that it never promises more time than there is; the
  // epsilon keeps whole hours whole (3 + 7/24 is just under 79 hours).
  const hours = Math.floor(days * 24 + 1e-6);
  if (hours < 1) return "< 1 sa";
  const whole = Math.floor(hours / 24);
  return [whole > 0 && `${whole} gün`, hours % 24 > 0 && `${hours % 24} sa`].filter(Boolean).join(" ");
}

// ─── Lich and Sister ──────────────────────────────────────────────────────────

export type AdversaryKind = "lich" | "sister";

export type AdversaryElement = "toxin" | "heat" | "magnetic" | "cold" | "electricity" | "radiation" | "impact";

export interface AdversaryAuctionRow {
  id: string;
  seller: string;
  status: string;
  weapon: string;
  weapon_name: string;
  element: string;
  damage: number;
  has_ephemera: boolean;
  ephemera: string | null;
  buyout_price: number;
  starting_price: number;
}

export interface AdversarySearchResult {
  kind: AdversaryKind;
  total_found: number;
  min_price: number | null;
  median_price: number | null;
  p75_price: number | null;
  auctions: AdversaryAuctionRow[];
}

export const ADVERSARY_ELEMENTS: readonly { id: AdversaryElement; label: string }[] = [
  { id: "toxin", label: "Toxin" },
  { id: "heat", label: "Heat" },
  { id: "magnetic", label: "Magnetic" },
  { id: "cold", label: "Cold" },
  { id: "electricity", label: "Electricity" },
  { id: "radiation", label: "Radiation" },
  { id: "impact", label: "Impact" },
];

export type AdversaryWeapon = { slug: string; name: string };

export const KUVA_WEAPONS: readonly AdversaryWeapon[] = [
  { slug: "kuva_nukor", name: "Kuva Nukor" },
  { slug: "kuva_bramma", name: "Kuva Bramma" },
  { slug: "kuva_zarr", name: "Kuva Zarr" },
  { slug: "kuva_hek", name: "Kuva Hek" },
  { slug: "kuva_tonkor", name: "Kuva Tonkor" },
  { slug: "kuva_ogris", name: "Kuva Ogris" },
  { slug: "kuva_chakkhurr", name: "Kuva Chakkhurr" },
  { slug: "kuva_brakk", name: "Kuva Brakk" },
  { slug: "kuva_kohm", name: "Kuva Kohm" },
  { slug: "kuva_hind", name: "Kuva Hind" },
  { slug: "kuva_karak", name: "Kuva Karak" },
  { slug: "kuva_quartakk", name: "Kuva Quartakk" },
  { slug: "kuva_shildeg", name: "Kuva Shildeg" },
  { slug: "kuva_ayanga", name: "Kuva Ayanga" },
  { slug: "kuva_grattler", name: "Kuva Grattler" },
  { slug: "kuva_sobek", name: "Kuva Sobek" },
  { slug: "kuva_seer", name: "Kuva Seer" },
  { slug: "kuva_twin_stubbas",name: "Kuva Twin Stubbas" },
  { slug: "kuva_drakgoon", name: "Kuva Drakgoon" },
  { slug: "kuva_kraken", name: "Kuva Kraken" },
];

export const TENET_WEAPONS: readonly AdversaryWeapon[] = [
  { slug: "tenet_arca_plasmor", name: "Tenet Arca Plasmor" },
  { slug: "tenet_cycron", name: "Tenet Cycron" },
  { slug: "tenet_envoy", name: "Tenet Envoy" },
  { slug: "tenet_plinx", name: "Tenet Plinx" },
  { slug: "tenet_glaxion", name: "Tenet Glaxion" },
  { slug: "tenet_tetra", name: "Tenet Tetra" },
  { slug: "tenet_flux_rifle", name: "Tenet Flux Rifle" },
  { slug: "tenet_detron", name: "Tenet Detron" },
  { slug: "tenet_spirex", name: "Tenet Spirex" },
  { slug: "tenet_diplos", name: "Tenet Diplos" },
];

/** "toxin" → "Toxin"; an element this list does not know is only capitalised. */
export const elementLabel = (element: string) =>
  ADVERSARY_ELEMENTS.find(e => e.id === element)?.label ?? element.charAt(0).toUpperCase() + element.slice(1);

/** The message to a Lich or Sister seller. Only ever copied; the player pastes it. */
export function lichWhisper(
  row: Pick<AdversaryAuctionRow, "seller" | "weapon_name" | "element" | "damage" | "has_ephemera" | "buyout_price">,
): string {
  const seller = cleanSingleLine(row.seller);
  if (!seller) return "";
  const weapon = cleanSingleLine(row.weapon_name);
  const bonus = `${cleanSingleLine(elementLabel(row.element))} ${row.damage}%${row.has_ephemera ? " + Ephemera" : ""}`;
  return `/w ${seller} Hi! I want to buy your ${weapon} (${bonus}) for ${row.buyout_price}p. (warframe.market)`;
}
