// Picture addresses come from warframe.market data and its on-disk cache, so
// they are checked before the webview is asked to load them.

const TRUSTED_IMAGE_PREFIXES = ["https://warframe.market/", "https://cdn.warframestat.us/"];

/** `url` when it points at a trusted HTTPS picture host, otherwise `undefined`. */
export function safeImageUrl(url?: string | null): string | undefined {
  return url && TRUSTED_IMAGE_PREFIXES.some(prefix => url.startsWith(prefix)) ? url : undefined;
}
