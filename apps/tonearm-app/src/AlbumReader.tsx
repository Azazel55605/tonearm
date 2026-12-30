/** Artwork, booklets and liner notes of an album, over whatever was open. Playback carries on. */
import {
  createContext,
  useContext,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
} from "react";
import { BookOpen, ChevronLeft, ChevronRight, RotateCw, X, ZoomIn, ZoomOut } from "lucide-react";
import { Button, IconButton, SelectField, useSwipe } from "@tonearm/design";
import { CopyLink } from "./Attribution";
import {
  MAX_ZOOM,
  ReaderView,
  isFront,
  sourceText,
  useReader,
  useZoom,
  type ReaderAlbum,
} from "./reader";

/** Opens the reader; null where there is none. */
export const OpenReader = createContext<((album: ReaderAlbum) => void) | null>(null);

/** The button beside an album's other actions; `compact` where there's no room for words. */
export function ReaderButton({ album, compact }: { album: ReaderAlbum; compact?: boolean }) {
  const open = useContext(OpenReader);
  if (open && compact)
    return (
      <IconButton
        label="Artwork & booklet"
        icon={<BookOpen size={20} />}
        onClick={() => open(album)}
      />
    );
  return (
    open && (
      <Button variant="ghost" icon={<BookOpen size={16} />} onClick={() => open(album)}>
        Artwork &amp; booklet
      </Button>
    )
  );
}

const STEP = 1.5;

export function AlbumReader({ album, onClose }: { album: ReaderAlbum; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const frame = useRef<HTMLDivElement>(null);
  const r = useReader(album);
  const { page } = r;
  const scope = `${page?.id}/${r.sheet}`;
  const { zoom, zoomTo } = useZoom(frame, scope);
  const notes = !!page && !isFront(page) && page.mime === "text/plain";
  const zoomed = zoom > 1;

  useLayoutEffect(() => {
    const d = dialog.current;
    d?.showModal?.();
    // The reader, not its first button, so the arrow keys turn pages straight away.
    d?.focus();
    return () => d?.close?.();
  }, []);

  const swipe = useSwipe({
    scope,
    left: zoomed ? undefined : (r.next ?? undefined),
    right: zoomed ? undefined : (r.previous ?? undefined),
  });

  // Two fingers zoom around the point between them.
  const pinch = useRef<{ distance: number; zoom: number } | null>(null);
  const onPinch = useEffectEvent((e: TouchEvent) => {
    const [a, b] = [e.touches[0], e.touches[1]];
    if (!a || !b || notes) {
      pinch.current = null;
      return;
    }
    if (e.cancelable) e.preventDefault();
    const distance = Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);
    if (e.type === "touchstart" || !pinch.current) {
      pinch.current = { distance, zoom };
      return;
    }
    zoomTo((pinch.current.zoom * distance) / (pinch.current.distance || 1), {
      x: (a.clientX + b.clientX) / 2,
      y: (a.clientY + b.clientY) / 2,
    });
  });
  useEffect(() => {
    const el = frame.current;
    if (!el) return;
    const handle = (e: TouchEvent) => onPinch(e);
    const events = ["touchstart", "touchmove", "touchend", "touchcancel"] as const;
    for (const type of events) el.addEventListener(type, handle, { passive: false });
    return () => {
      for (const type of events) el.removeEventListener(type, handle);
    };
  }, []);

  const keys = useEffectEvent((e: KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.target instanceof Element && e.target.closest("input, [role=combobox], [role=listbox]"))
      return;
    const pan = zoomed && frame.current;
    const act = {
      ArrowLeft: () => (pan ? pan.scrollBy(-80, 0) : r.previous?.()),
      ArrowRight: () => (pan ? pan.scrollBy(80, 0) : r.next?.()),
      ArrowUp: () => frame.current?.scrollBy(0, -80),
      ArrowDown: () => frame.current?.scrollBy(0, 80),
      PageUp: r.previous,
      PageDown: r.next,
      "+": () => zoomTo(zoom * STEP),
      "=": () => zoomTo(zoom * STEP),
      "-": () => zoomTo(zoom / STEP),
      "0": () => zoomTo(1),
    }[e.key];
    if (act === undefined) return;
    e.preventDefault();
    act?.();
  });
  // From anywhere: a focused zoom button goes away on a page of notes, and focus with it.
  useEffect(() => {
    const handle = (e: KeyboardEvent) => keys(e);
    window.addEventListener("keydown", handle);
    return () => window.removeEventListener("keydown", handle);
  }, []);

  // A mouse drags a zoomed page around.
  const drag = useRef<{ x: number; y: number } | null>(null);

  return (
    <dialog
      ref={dialog}
      className="app-reader"
      aria-label={`Artwork and booklet of ${album.title}`}
      tabIndex={-1}
      onClose={(e) => {
        if (e.target === e.currentTarget && !e.currentTarget.open) onClose();
      }}
    >
      <header className="app-reader__bar">
        <div className="app-reader__title">
          <h1 className="ta-title">{album.title}</h1>
          <p className="ta-secondary">{album.artist}</p>
        </div>
        {!notes && page && (
          <>
            <IconButton
              label="Zoom out"
              icon={<ZoomOut size={20} />}
              disabled={!zoomed}
              onClick={() => zoomTo(zoom / STEP)}
            />
            <IconButton
              label="Zoom in"
              icon={<ZoomIn size={20} />}
              disabled={zoom >= MAX_ZOOM}
              onClick={() => zoomTo(zoom * STEP)}
            />
          </>
        )}
        <IconButton label="Close" icon={<X size={20} />} onClick={onClose} />
      </header>
      <div
        ref={frame}
        className="app-reader__frame"
        data-kind={notes ? "notes" : undefined}
        data-zoomed={zoomed || undefined}
        {...swipe}
        onDoubleClick={(e) => {
          if (!notes) zoomTo(zoomed ? 1 : 2.5, { x: e.clientX, y: e.clientY });
        }}
        onMouseDown={(e) => {
          if (!zoomed || e.button !== 0) return;
          e.preventDefault();
          drag.current = { x: e.clientX, y: e.clientY };
        }}
        onMouseMove={(e) => {
          if (!drag.current || !e.buttons) return;
          e.currentTarget.scrollBy(drag.current.x - e.clientX, drag.current.y - e.clientY);
          drag.current = { x: e.clientX, y: e.clientY };
        }}
        onMouseUp={() => (drag.current = null)}
      >
        <div
          className="app-reader__sheet"
          style={notes ? undefined : { inlineSize: `${zoom * 100}%`, blockSize: `${zoom * 100}%` }}
        >
          {page ? (
            <ReaderView
              key={page.id}
              albumId={album.id}
              reader={r}
              page={page}
              zoom={zoom}
              problem={(message) => (
                <div className="app-reader__problem" role="alert">
                  <p>
                    Couldn’t show {page.label}. {message}
                  </p>
                  <div>
                    <Button icon={<RotateCw size={16} />} onClick={r.reload}>
                      Try again
                    </Button>
                    {r.next && (
                      <Button variant="ghost" onClick={r.next}>
                        Skip this page
                      </Button>
                    )}
                  </div>
                </div>
              )}
            />
          ) : (
            <p className="app-reader__wait ta-secondary" role="status">
              {r.searching ? "Looking for artwork…" : (r.note ?? "This album has no artwork.")}
            </p>
          )}
        </div>
      </div>
      <footer className="app-reader__foot">
        <div className="app-reader__turn">
          <IconButton
            variant="glass"
            label="Previous page"
            icon={<ChevronLeft size={20} />}
            disabled={!r.previous}
            onClick={() => r.previous?.()}
          />
          {r.pages.length > 1 && page ? (
            <SelectField
              hideLabel
              label="Page"
              className="app-reader__pick"
              value={page.id}
              onChange={(e) => r.open(e.target.value)}
              options={r.pages.map((p, i) => ({ value: p.id, label: `${i + 1}. ${p.label}` }))}
            />
          ) : (
            <span>{page?.label}</span>
          )}
          <IconButton
            variant="glass"
            label="Next page"
            icon={<ChevronRight size={20} />}
            disabled={!r.next}
            onClick={() => r.next?.()}
          />
        </div>
        <p className="app-reader__about ta-secondary">
          {page && (
            <span aria-live="polite">
              {r.index + 1} of {r.pages.length}
              {r.sheets > 1 && ` · page ${r.sheet} of ${r.sheets}`} · {sourceText(page)}
            </span>
          )}
          {page && !isFront(page) && page.sourceUrl && (
            <CopyLink key={page.id} url={page.sourceUrl} label="Copy source link" />
          )}
        </p>
        {(r.error ?? r.note ?? (r.searching && page)) && (
          <p className="app-reader__note ta-secondary" role={r.error ? "alert" : "status"}>
            {r.error
              ? `Couldn’t look for more pages. ${r.error}`
              : r.searching
                ? "Looking for more pages…"
                : page && r.note}{" "}
            {r.retry && (
              <Button size="sm" variant="ghost" onClick={r.retry}>
                Try again
              </Button>
            )}
          </p>
        )}
      </footer>
    </dialog>
  );
}
