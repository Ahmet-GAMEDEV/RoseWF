export interface WfmCreateOrderArgs extends Record<string, unknown> {
  itemId: string;
  orderType: "sell" | "buy";
  platinum: number;
  quantity: number;
  visible: boolean;
  modRank?: number | null;
  subtype?: string | null;
  /** Required for bulk-tradable items, forbidden otherwise. */
  perTrade?: number | null;
}

export interface WfmUpdateOrderArgs extends Record<string, unknown> {
  orderId: string;
  platinum: number;
  quantity: number;
  visible: boolean;
}

export interface WfmSetAuctionVisibleArgs extends Record<string, unknown> {
  auctionId: string;
  visible: boolean;
}

export interface WfmSaveCredentialsArgs extends Record<string, unknown> {
  email: string;
  token: string;
}

export type WfmCredentials = [email: string, token: string];
export type WfmSession = [username: string, status: string];
