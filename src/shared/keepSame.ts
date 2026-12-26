/** `previous` when `next` is the same data, so that memoized views skip it.
 *  Every poll parses its answer anew, which makes all its objects new ones.
 *  Only for JSON data whose keys always come in the same order. */
export const keepSame = <T>(previous: T | undefined, next: T): T =>
  previous !== undefined && JSON.stringify(previous) === JSON.stringify(next) ? previous : next;
