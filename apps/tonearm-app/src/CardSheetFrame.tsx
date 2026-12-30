/** The server's print document on screen: the exact page that is exported, scaled to fit. */
import { useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { cardFrame } from "./cardPrint";
import type { PrintPreview } from "./musicCards";

export function CardSheetFrame({
  sheet,
  single = false,
  stale = false,
}: {
  sheet: PrintPreview;
  /** One card at its own size, shown as an object rather than a page. */
  single?: boolean;
  /** A newer one is on its way. */
  stale?: boolean;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const measure = () => setWidth(el.clientWidth);
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  const frame = cardFrame(sheet, width);
  return (
    <div
      ref={box}
      className="app-card-frame"
      data-single={single || undefined}
      data-stale={stale || undefined}
      style={
        {
          blockSize: `${frame.height * frame.scale}px`,
          "--sheet-ratio": sheet.pageWidthMm / sheet.pageHeightMm,
        } as CSSProperties
      }
    >
      <iframe
        title="Print preview"
        sandbox=""
        srcDoc={sheet.html}
        scrolling="no"
        tabIndex={-1}
        style={{
          inlineSize: `${frame.width}px`,
          blockSize: `${frame.height}px`,
          transform: `scale(${frame.scale})`,
        }}
      />
    </div>
  );
}
