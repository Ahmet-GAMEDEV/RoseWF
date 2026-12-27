// Mirrors `Snapshot` in src-tauri/src/seller/engine.rs.

export type Mode = "stopped" | "trial" | "live";

export interface SellerConfig {
  maxListings: number;
  minPrice: number;
  minWeeklySales: number;
  sellSingles: boolean;
  keepUnbuiltSets: boolean;
  dailyTrades: number;
  autoStatus: boolean;
  resumeOnStart: boolean;
  cycleMinutes: number;
  locked: string[];
  risingMarginPct: number;
  thankYouMessage: string;
  autoCopyThankYou: boolean;
  ducatThresholds: DucatThresholds;
  minimizeToTray: boolean;
  soundAlerts: boolean;
  flashTaskbar: boolean;
  strategy: Strategy;
  missionStatusMode: MissionStatusMode;
  autoCopyOffer: OfferAutoCopy;
  autoCloseBuyOrders: boolean;
  autoBuy: BuyConfig;
  quietHours?: QuietHours;
  blockedBuyers?: string[];
  autoBlockLowballStrikes?: number;
  tradeReserve?: TradeReserve;
  /** Platinum to reach in a day; 0 = no goal. */
  dailyPlatGoal?: number;
  invisibleAtDailyGoal?: boolean;
}

/** Keeps the last trades of the day for offers worth at least `minPrice`. */
export interface TradeReserve {
  enabled: boolean;
  reserveTrades: number;
  minPrice: number;
}

/** Scheduled daily quiet window (local hour 0-23). */
export interface QuietHours {
  enabled: boolean;
  startHour: number;
  endHour: number;
  muteSounds: boolean;
  goInvisible: boolean;
}

/** The automatic buyer. Off by default: it commits platinum. */
export interface BuyConfig {
  enabled: boolean;
  maxOrders: number;
  maxBudget: number;
  minProfit: number;
  minMarginPct: number;
  minWeeklySales: number;
  maxItemPrice: number;
  /** Slugs to buy; empty picks from the whole market. */
  targets: string[];
}

export type Strategy = "balanced" | "fastCash" | "maxPlatPerTrade";

export type MissionStatusMode = "off" | "online" | "invisible";
export type OfferAutoCopy = "off" | "invite" | "reply";

/** Least platinum to list a prime part worth up to 25, up to 65 and more ducats. */
export interface DucatThresholds { low: number; mid: number; high: number }

export interface SellLine {
  key: string;
  slug: string;
  name: string;
  kind: "set" | "primePart" | "mod" | "arcane" | "relic" | "riven" | "other";
  rank: number | null;
  subtype: string | null;
  quantity: number;
  price: number;
  value: number;
  weekly: number;
  trendPct: number;
  trend: "falling" | "stable" | "rising";
  marginNote: string | null;
  reason: string;
  buyer: { user: string; price: number } | null;
}

export interface DucatLine { slug: string; name: string; quantity: number; ducats: number; platValue: number | null }
export interface KeepLine { slug: string; name: string; quantity: number; reason: string }

export interface Plan {
  createdAt: string;
  inventoryAt: string;
  sell: SellLine[];
  waiting: SellLine[];
  ducats: DucatLine[];
  kept: KeepLine[];
  unknown: string[];
  notes: string[];
  nearSets: NearSetLine[];
  buy: BuyLine[];
}

/** One buy order (WTB) worth having open. */
export interface BuyLine {
  key: string;
  slug: string;
  name: string;
  itemId: string;
  rank: number | null;
  subtype: string | null;
  bulk: boolean;
  bid: number;
  maxBid: number;
  quantity: number;
  topCompetitorBid: number | null;
  lowestAsk: number;
  expectedSell: number;
  expectedProfit: number;
  marginPct: number;
  weekly: number;
  trendPct: number;
  reason: string;
}

/** A prime set that is one kind of part short of being worth more than its pieces. */
export interface NearSetLine {
  setSlug: string;
  setName: string;
  missingSlug: string;
  missingName: string;
  missingQty: number;
  ownedParts: number;
  totalParts: number;
  setValue: number;
  missingCost: number;
  ownedValue: number;
  netProfit: number;
  built: boolean;
}

export type OfferStage = "new" | "invited" | "busy" | "countered" | "done";

export interface Offer {
  id: number;
  at: string;
  from: string;
  item: string;
  price: number;
  listedPrice: number | null;
  marketValue: number | null;
  diffPct: number | null;
  accept: boolean;
  verdict: string;
  reply: string;
  trendPct?: number | null;
  trend?: "falling" | "stable" | "rising" | null;
  autoCopied?: "invite" | "reply" | "busy" | null;
  stage?: OfferStage;
  counterReply?: string | null;
  lowballStrikes?: number;
}

export interface Sale { at: string; player: string; items: string[]; platinum: number; thankYou?: string | null }
export interface TopSoldItem { name: string; count: number; platinum: number }
/** One UTC day; `date` is `YYYY-MM-DD`, `platinum` is net. */
export interface DailyStat { date: string; platinum: number; count: number }
export interface SalesSummary {
  todayPlat: number;
  todayCount: number;
  weekPlat: number;
  weekCount: number;
  totalPlat: number;
  totalCount: number;
  /** Gross: what sales brought in and purchases cost, both positive. */
  soldPlat: number;
  soldCount: number;
  boughtPlat: number;
  boughtCount: number;
  topItems: TopSoldItem[];
  /** The last 14 days, oldest first. */
  dailySeries: DailyStat[];
}
/** Payload of the `trade-completed` event. */
export interface TradeCompleted { player: string; items: string[]; platinum: number; thankYou: string | null; autoCopy: boolean; copied?: boolean }
export interface LogLine { id: number; at: string; level: string; text: string }
export interface Managed { key: string; name: string; slug: string; price: number; quantity: number; visible: boolean; listedAt: string; repricedAt?: string | null }

/** Answer of `app_memory_info` and `app_trim_memory`: the app's main process only. */
export interface MemoryInfo {
  rssBytes: number | null;
  mode: Mode;
  holdingGameData: boolean;
  holdingCatalog: boolean;
}

export interface SellerState {
  version: number;
  mode: Mode;
  busy: boolean;
  error: string | null;
  username: string | null;
  gameRunning: boolean;
  inMission: boolean;
  inQuietHours?: boolean;
  reserveActive?: boolean;
  dailyGoalReached?: boolean;
  lastCycle: string | null;
  plan: Plan | null;
  planVersion: number;
  /** The backend left `plan` out: the one already held is still current. */
  planUnchanged?: boolean;
  managed: Managed[];
  /** Open buy orders of the automatic buyer. */
  managedBuys: Managed[];
  offers: Offer[];
  sales: Sale[];
  tradesToday: number;
  salesSummary: SalesSummary;
  log: LogLine[];
  config: SellerConfig;
}
