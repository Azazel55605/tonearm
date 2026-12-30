import { useEffect, useEffectEvent, useLayoutEffect, useRef } from "react";
import { ReaderView, isFront, sourceText, useReader, useZoom, type ReaderAlbum } from "../reader";

/** Boxes read whole pages into memory; a TV needs no more than its own screen, twice over. */
const TV_PIXELS = 5_000_000;
const ZOOM = 2;
const PAN = 160;

/**
 * Artwork and booklets on the TV. Left and Right turn pages and OK zooms; while zoomed, the
 * arrows move around the page. Back returns to where it was opened. A page that can't be read
 * is tried again with OK.
 */
export function TvReader({ album, onClose }: { album: ReaderAlbum; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const frame = useRef<HTMLButtonElement>(null);
  const r = useReader(album);
  const { page } = r;
  const { zoom, zoomTo } = useZoom(frame, `${page?.id}/${r.sheet}`);
  const notes = !!page && !isFront(page) && page.mime === "text/plain";
  const zoomed = zoom > 1;
  // A whole page has nothing to scroll, so Down is free to ask the archive again.
  const again = page && !notes && !zoomed ? r.retry : null;
  const broken = () => !!frame.current?.querySelector("[data-broken]");

  useLayoutEffect(() => {
    const d = dialog.current;
    d?.showModal?.();
    frame.current?.focus();
    return () => d?.close?.();
  }, []);

  // All keys stay here while the reader is open, also in the Listening Room.
  const key = useEffectEvent((pressed: string) => {
    const el = frame.current;
    if (!el) return;
    if (pressed === "Enter") {
      if (broken() || (!page && r.retry)) r.reload();
      else if (!notes && page) zoomTo(zoomed ? 1 : ZOOM);
    } else if (pressed === "ArrowUp") el.scrollBy(0, -PAN);
    else if (pressed === "ArrowDown") {
      if (again) again();
      else el.scrollBy(0, PAN);
    } else if (zoomed) el.scrollBy(pressed === "ArrowLeft" ? -PAN : PAN, 0);
    else if (pressed === "ArrowLeft") r.previous?.();
    else r.next?.();
  });
  useEffect(() => {
    const original = window.__tonearmTVKey;
    if (!original) return;
    const mine: typeof original = (pressed) => {
      key(pressed);
      return false;
    };
    window.__tonearmTVKey = mine;
    return () => {
      if (window.__tonearmTVKey === mine) window.__tonearmTVKey = original;
    };
  }, []);

  const place =
    page &&
    [
      `${r.index + 1} of ${r.pages.length}`,
      r.sheets > 1 && `page ${r.sheet} of ${r.sheets}`,
      sourceText(page),
    ]
      .filter(Boolean)
      .join(" · ");
  const online = r.searching
    ? page && "Looking for more pages…"
    : r.error
      ? `Couldn’t look for more pages. ${r.error}`
      : r.note;
  return (
    <dialog
      ref={dialog}
      className="tv-reader"
      aria-label={`Artwork and booklet of ${album.title}`}
      onClose={(e) => {
        if (!e.currentTarget.open) onClose();
      }}
    >
      <button
        ref={frame}
        type="button"
        className="tv-reader__frame"
        data-tv-default
        data-zoomed={zoomed || undefined}
        data-kind={notes ? "notes" : undefined}
        aria-label={page ? `${page.label}, ${place}` : "Artwork and booklet"}
      >
        <span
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
              maxPixels={TV_PIXELS}
              problem={(message) => (
                <span className="app-reader__problem" role="alert" data-broken>
                  Couldn’t show {page.label}. {message} Press OK to try again
                  {r.next ? ", or Right for the next page." : "."}
                </span>
              )}
            />
          ) : (
            <span className="app-reader__wait" role="status">
              {r.searching ? "Looking for artwork…" : (r.note ?? "This album has no artwork.")}
            </span>
          )}
        </span>
      </button>
      <footer className="tv-reader__foot">
        <p className="tv-reader__label">{page?.label ?? album.title}</p>
        <p className="tv-hint" aria-live="polite">
          {[place, page && online].filter(Boolean).join(" · ")}
        </p>
        <p className="tv-hint tv-reader__keys">
          {notes
            ? "Up and Down scroll. Left and Right turn pages."
            : zoomed
              ? "Arrows move around the page. OK shows all of it."
              : again
                ? "Left and Right turn pages. OK zooms in. Down looks for missing pages again."
                : "Left and Right turn pages. OK zooms in."}
        </p>
      </footer>
    </dialog>
  );
}
