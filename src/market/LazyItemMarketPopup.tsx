import { lazy, Suspense, type ComponentProps } from "react";

const ItemMarketPopup = lazy(() => import("./ItemMarketPopup"));

/** The market popup, whose code is only loaded when one is first opened. */
export default function LazyItemMarketPopup(props: ComponentProps<typeof ItemMarketPopup>) {
  return (
    // Over the page like the popup itself, so that nothing below it moves.
    <Suspense fallback={(
      <div className="fixed inset-0 z-200 flex items-center justify-center bg-black/65 p-4 text-12 text-muted" role="status">Yükleniyor…</div>
    )}>
      <ItemMarketPopup {...props} />
    </Suspense>
  );
}
