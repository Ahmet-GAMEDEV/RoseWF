export const TAURI_COMMANDS = {
  WFM_GET_ITEM_INFO: "wfm_get_item_info",
  WFM_CREATE_ORDER: "wfm_create_order",
  WFM_GET_SESSION: "wfm_get_session",
  WFM_LOAD_CREDENTIALS: "wfm_load_credentials",
  WFM_SET_JWT: "wfm_set_jwt",
  WFM_SET_STATUS: "wfm_set_status",
} as const;

export const TAURI_EVENTS = {
  WFM_WHISPER: "wfm-whisper",
  LISTINGS_CHANGED: "listings-changed",
  TRADE_COMPLETED: "trade-completed",
  OFFER_RECEIVED: "offer-received",
  WATCHLIST_ALERT: "watchlist-alert",
  WATCHLIST_UPDATED: "watchlist-updated",
  WINDOW_HIDDEN: "window-hidden",
} as const;
