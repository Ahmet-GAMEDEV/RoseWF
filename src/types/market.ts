export interface WfmItem {
  id: string;
  item_name: string;
  url_name: string;
  thumb?: string | null;
}

/** Item detail returned by wfm_get_item_info. */
export interface WfmItemInfo {
  id: string;
  modMaxRank?: number;
  /** Relic refinements, riven states and the like; absent for most items. */
  subtypes?: string[];
  bulkTradable?: boolean;
}

export interface WfmItemOrders {
  sell: WfmPublicOrder[];
  buy: WfmPublicOrder[];
}

export interface WfmPublicOrder {
  id?: string;
  platinum: number;
  quantity: number;
  user: { ingameName: string; reputation: number; status: string };
  rank?: number;
  subtype?: string;
  /** Units per trade; `platinum` is the price of that whole bundle. */
  perTrade?: number;
}

export interface WfmManagedOrder {
  id: string;
  itemId?: string;
  rank?: number;
  subtype?: string;
  perTrade?: number;
  type: "sell" | "buy";
  platinum: number;
  quantity: number;
  visible: boolean;
  item?: { slug?: string; urlName?: string; url_name?: string; en?: { item_name: string }; i18n?: { en?: { name: string } } };
}

export interface WfmWhisper {
  from: string;
  item?: string;
  price?: number;
  /** The local player's own role in the trade: "buy" means `from` is the seller, "sell" means `from` is the buyer. Correct for both sent and received whispers — see `incoming`. */
  direction?: "buy" | "sell";
  /** True if the trade partner sent this whisper to us; false (or absent, for older events) if we sent it to them. */
  incoming?: boolean;
  timestamp: string;
}

export interface WfmRivenAttribute {
  url_name: string;
  positive: boolean;
  value: number;
}

export interface WfmAuction {
  id: string;
  starting_price: number;
  buyout_price: number | null;
  top_bid: number | null;
  bids: number;
  winner: { ingame_name: string } | null;
  is_closed: boolean;
  is_direct_sell: boolean;
  visible: boolean;
  note: string;
  minimal_reputation: number;
  item: {
    weapon_url_name: string;
    name: string;
    mastery_level: number;
    mod_rank: number;
    re_rolls: number;
    polarity: string;
    attributes: WfmRivenAttribute[];
  };
}

export interface WfmStatPoint {
  datetime: string;
  median: number;
  volume: number;
  /** Mods and arcanes have one bucket a day for rank 0 and one for the maximum. */
  mod_rank?: number;
  subtype?: string;
}
