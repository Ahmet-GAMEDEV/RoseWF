// Mirrors `src-tauri/src/seller/intel.rs`. The report is serialized with the
// Rust field names (snake_case); `Option` arrives as `null`.

export type IntelCategory = "arcane" | "primeSet" | "primePart" | "mod" | "relic" | "riven" | "other";

export type CategoryShare = {
  category: IntelCategory;
  label: string;
  volume: number;
  volume_pct: number;
  turnover: number;
  turnover_pct: number;
  item_count: number;
  avg_price: number;
};

export type MarketMover = {
  name: string;
  slug: string;
  category: IntelCategory;
  median: number;
  volume: number;
  turnover: number;
};

export type DropSource = {
  location: string;
  /** Percent. */
  chance: number;
};

export type RelicSource = {
  relic_name: string;
  rarity: string;
  intact_chance: number;
  radiant_chance: number;
  vaulted: boolean;
  best_node: DropSource | null;
};

export type PrimeFarmRow = {
  name: string;
  slug: string;
  median: number;
  volume: number;
  turnover: number;
  vaulted: boolean;
  relics: RelicSource[];
};

export type ModFarmRow = {
  name: string;
  slug: string;
  median: number;
  volume: number;
  turnover: number;
  sources: DropSource[];
};

export type RivenMarketRow = {
  weapon: string;
  weapon_slug: string;
  item_type: string;
  unrolled_median: number | null;
  unrolled_avg: number | null;
  rolled_median: number | null;
  rolled_avg: number | null;
  min: number;
  max: number;
  stddev: number;
  popularity: number;
  headline_price: number;
};

export type VeiledRivenRow = {
  item_type: string;
  median: number;
  avg: number;
  min: number;
  max: number;
  popularity: number;
};

export type RivenStatEntry = { tag: string; value: number };

export type OwnedRivenValuation = {
  item_id: string;
  mod_name: string;
  weapon: string | null;
  weapon_slug: string | null;
  item_type: string;
  veiled: boolean;
  polarity: string | null;
  mod_rank: number;
  lvl_req: number | null;
  rerolls: number;
  count: number;
  buffs: RivenStatEntry[];
  curses: RivenStatEntry[];
  est_min: number | null;
  est_typical: number | null;
  est_high: number | null;
  basis: string;
};

export type OwnedRelicCounts = {
  intact: number;
  exceptional: number;
  flawless: number;
  radiant: number;
  total: number;
};

export type RelicVerdict = "radshare" | "sellSealed" | "openIntact" | "ducatFodder" | "noData";

export type RelicRewardLine = {
  name: string;
  slug: string | null;
  rarity: string;
  intact_chance: number;
  radiant_chance: number;
  price: number;
  ducats: number;
};

export type RelicAdvisorRow = {
  name: string;
  slug: string;
  tier: string;
  vaulted: boolean;
  best_node: DropSource | null;
  owned: OwnedRelicCounts;
  solo_intact_ev: number;
  solo_radiant_ev: number;
  intshare_ev: number;
  radshare_ev: number;
  solo_intact_ducats: number;
  solo_radiant_ducats: number;
  trace_gain_solo: number;
  trace_gain_radshare: number;
  sealed_intact_price: number | null;
  sealed_radiant_price: number | null;
  sealed_volume: number;
  top_reward: string | null;
  top_reward_price: number;
  verdict: RelicVerdict;
  verdict_reason: string;
  rewards: RelicRewardLine[];
};

export type SetPartLine = {
  name: string;
  slug: string;
  qty: number;
  unit_price: number;
  total_price: number;
  volume: number;
  daily_volume: number;
  owned: number;
};

export type SetVerdict = "assemble" | "partOut" | "fair";

export type LiquidityTier = "high" | "medium" | "low";

export type SetArbitrageRow = {
  name: string;
  slug: string;
  set_price: number;
  parts_sum: number;
  /** `set_price - parts_sum`: above 0 favours assembling, below 0 parting out. */
  diff: number;
  margin_pct: number;
  profit_per_trade: number;
  set_volume: number;
  set_daily_vol: number;
  bottleneck_daily_vol: number;
  bottleneck_part: string;
  liquidity: LiquidityTier;
  verdict: SetVerdict;
  vaulted: boolean;
  exact_recipe: boolean;
  total_part_copies: number;
  owned_copies: number;
  missing_cost: number;
  parts: SetPartLine[];
};

export type HistoryPoint = {
  /** "2026-12-25". */
  date: string;
  price: number;
  volume: number;
};

export type StockpileSignal = "strongBuy" | "buyDip" | "sellPeak" | "watchRise";

/** All figures are of the unranked, intact form. */
export type StockpileRow = {
  name: string;
  slug: string;
  category: IntelCategory;
  signal: StockpileSignal;
  signal_reason: string;
  /** Volume-weighted price of the last two days with sales. */
  latest_price: number;
  /** Mean of the daily prices over the whole window. */
  sma_price: number;
  dev_pct: number;
  z_score: number;
  period_min: number;
  period_max: number;
  /** Where the latest price lies between the minimum (0) and the maximum (100). */
  range_pos_pct: number;
  /** 20th and 80th percentile of the daily prices. */
  support_price: number;
  resistance_price: number;
  avg_daily_vol: number;
  vol_trend_pct: number;
  vaulted: boolean;
  owned: number;
  /** Oldest first. */
  history: HistoryPoint[];
};

export type BaroVerdict = "buyProfit" | "buyFair" | "skip" | "untradable";

export type BaroItemRow = {
  name: string;
  slug: string | null;
  ducats: number;
  credits: number;
  tradable: boolean;
  median_price: number | null;
  daily_volume: number;
  plat_per_100_ducats: number | null;
  /** What the ducats of the item cost in platinum. */
  implied_plat_cost: number | null;
  net_profit: number | null;
  owned: number;
  verdict: BaroVerdict;
};

export type BaroReport = {
  active: boolean;
  location: string;
  /** ISO 8601. */
  activation: string | null;
  expiry: string | null;
  implied_ducats_per_plat: number | null;
  items: BaroItemRow[];
};

/** A prime part as a source of ducats. */
export type DucanatorRow = {
  name: string;
  slug: string;
  ducats: number;
  median: number;
  daily_volume: number;
  ducats_per_plat: number;
  plat_per_100_ducats: number;
  owned: number;
};

export type SyndicateKind = "augment" | "weaponAugment" | "weapon" | "archwingPart" | "special";

export type SyndicateOfferRow = {
  name: string;
  slug: string;
  kind: SyndicateKind;
  /** The warframe an augment is for. */
  warframe: string | null;
  /** Everyone who sells it; ids as in `SYNDICATES` of helpers.ts. */
  syndicates: string[];
  /** Kahl's prices are in Stock. */
  standing_cost: number;
  median: number;
  daily_volume: number;
  /** 0 for what is not paid in standing. */
  plat_per_25k: number;
  liquidity: LiquidityTier;
};

export type MarketIntelReport = {
  window_days: number;
  sampled_days: number;
  generated_at: string;
  price_source: "relics.run" | "mirror" | "none";
  category_shares: CategoryShare[];
  top_by_volume: MarketMover[];
  top_by_turnover: MarketMover[];
  top_by_price: MarketMover[];
  prime_farms: PrimeFarmRow[];
  mod_farms: ModFarmRow[];
  riven_market: RivenMarketRow[];
  veiled_rivens: VeiledRivenRow[];
  my_rivens: OwnedRivenValuation[];
  relic_advisor: RelicAdvisorRow[];
  set_arbitrage: SetArbitrageRow[];
  stockpile_signals: StockpileRow[];
  baro: BaroReport | null;
  ducanator: DucanatorRow[];
  syndicate_offers: SyndicateOfferRow[];
  notes: string[];
};

/** One auction of `wfm_search_riven_auctions`; passed through from warframe.market. */
export type LiveRivenAuction = {
  id: string;
  buyout_price: number | null;
  starting_price: number | null;
  top_bid: number | null;
  rerolls: number | null;
  mod_rank: number | null;
  mastery_level: number | null;
  polarity: string | null;
  name: string | null;
  attributes: { url_name: string; positive: boolean; value: number }[] | null;
  owner_name: string | null;
  owner_status: string | null;
};
