/** What the album reader shows and where it is; the desktop, phone and TV readers share it. */
import {
  useCallback,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import {
  albumMaterial,
  albumMaterials,
  type AlbumMaterial,
  type AlbumMaterials,
} from "./albumMaterials";
import { artUrl, errorText, type Album, type Track } from "./bridge";
import type { PdfBook } from "./pdf";

export interface ReaderAlbum {
  id: number;
  title: string;
  artist: string;
  artworkId: number | null;
}

export const readerAlbum = (a: Album): ReaderAlbum => ({
  id: a.id,
  title: a.title,
  artist: a.artist.name,
  artworkId: a.artwork?.id ?? null,
});

/** The album of a library track; streams and generated sound have none. */
export const readerAlbumOf = (t: Track | null | undefined): ReaderAlbum | null =>
  !t || t.provider || t.ambient
    ? null
    : {
        id: t.album.id,
        title: t.album.name,
        artist: t.albumArtist.name,
        artworkId: t.artworkId,
      };

/** The album's own cover comes first and works without a list of materials. */
export type ReaderPage = { id: "front"; label: string; art: string } | AlbumMaterial;
export const isFront = (p: ReaderPage): p is Extract<ReaderPage, { id: "front" }> =>
  p.id === "front";

const sources: Record<AlbumMaterial["source"], string> = {
  file: "From the album’s folder",
  embedded: "From the music files",
  coverArtArchive: "Cover Art Archive",
};
export const sourceText = (p: ReaderPage) => (isFront(p) ? "Album cover" : sources[p.source]);

/** A line about the online search, when there is something to say. */
export function archiveNote(list: AlbumMaterials | undefined, extras: boolean): string | null {
  switch (list?.archiveStatus) {
    case "stale":
    case "unavailable":
      return "The Cover Art Archive didn’t respond. Pages may be missing.";
    case "offline":
      return extras ? "Showing the pages saved on this device." : "No other pages are saved here.";
    case "disabled":
      return extras ? null : "No other artwork in this album’s folder. Online cover art is off.";
    case "unmatched":
      return extras
        ? null
        : "No other artwork in this album’s folder. The exact edition isn’t known, so none was looked up online.";
    case "local":
    case "available":
    case "missing":
      return extras ? null : "No other artwork was found for this album.";
    default:
      return null;
  }
}

const canRetry = (s: AlbumMaterials["archiveStatus"] | undefined) =>
  s === "stale" || s === "unavailable";

export interface Reader {
  pages: ReaderPage[];
  index: number;
  page: ReaderPage | undefined;
  /** Where in a PDF; its pages turn like the others. */
  sheet: number;
  sheets: number;
  searching: boolean;
  /** Why the list couldn't be read. The cover still shows. */
  error: string | null;
  note: string | null;
  retry: (() => void) | null;
  attempt: number;
  open: (id: string) => void;
  /** Null at either end. */
  next: (() => void) | null;
  previous: (() => void) | null;
  onSheets: (n: number) => void;
  onProblem: () => void;
  reload: () => void;
}

export function useReader(album: ReaderAlbum): Reader {
  const [list, setList] = useState<AlbumMaterials>();
  const [searching, setSearching] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [at, setAt] = useState({ id: "", index: 0, sheet: 1 });
  const [book, setBook] = useState({ id: "", sheets: 1 });
  const [attempt, setAttempt] = useState(0);
  const run = useRef(0);
  const reread = useRef(new Set<string>());

  // Local pages first; then, if the exact edition is known, the full list replaces them.
  const read = useCallback(
    async (online: boolean) => {
      const mine = ++run.current;
      const current = () => run.current === mine;
      try {
        const first = await albumMaterials(album.id, online);
        if (!current()) return;
        setList(first);
        if (!online && first.archiveStatus === "pending") {
          const full = await albumMaterials(album.id, true).catch((): AlbumMaterials => ({
            ...first,
            archiveStatus: "unavailable",
          }));
          if (current()) setList(full);
        }
      } catch (e) {
        if (current()) setError(errorText(e));
      } finally {
        if (current()) setSearching(false);
      }
    },
    [album.id],
  );
  const load = (online = false) => {
    setSearching(true);
    setError(null);
    void read(online);
  };
  useEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect -- set only once the reply is in
    void read(false);
    const runs = run;
    return () => {
      runs.current++;
    };
  }, [read]);

  const art = artUrl(album.artworkId, 1024);
  const pages: ReaderPage[] = [
    ...(art ? [{ id: "front" as const, label: "Front cover", art }] : []),
    ...(list?.items ?? []),
  ];
  const found = pages.findIndex((p) => p.id === at.id);
  const index = found >= 0 ? found : Math.max(0, Math.min(at.index, pages.length - 1));
  const page = pages[index];
  const sheets = page && book.id === page.id ? book.sheets : 1;
  const sheet = found >= 0 ? Math.min(at.sheet, sheets) : 1;
  const go = (to: number, toSheet = 1) => {
    const p = pages[to];
    if (p) setAt({ id: p.id, index: to, sheet: toSheet });
  };
  const status = list?.archiveStatus;
  return {
    pages,
    index,
    page,
    sheet,
    sheets,
    searching,
    error,
    note: searching ? null : archiveNote(list, (list?.items.length ?? 0) > 0),
    retry: searching ? null : error ? () => load() : canRetry(status) ? () => load(true) : null,
    attempt,
    open: (id) => go(pages.findIndex((p) => p.id === id)),
    next:
      sheet < sheets
        ? () => go(index, sheet + 1)
        : index < pages.length - 1
          ? () => go(index + 1)
          : null,
    // Back into a PDF lands on its last page, once it says how many there are.
    previous:
      sheet > 1 ? () => go(index, sheet - 1) : index > 0 ? () => go(index - 1, Infinity) : null,
    onSheets: (n) => page && setBook({ id: page.id, sheets: n }),
    // A page that's gone or replaced: read the list again, once per page.
    onProblem: () => {
      if (!page || isFront(page) || reread.current.has(page.id)) return;
      reread.current.add(page.id);
      load(status === "available" || status === "stale");
    },
    reload: () => {
      setAttempt((n) => n + 1);
      load(status === "available" || canRetry(status));
    },
  };
}

type Loaded = { image: string } | { text: string } | { book: PdfBook };

/** One page's bytes, released as soon as another page or album is shown. */
function useMaterial(
  albumId: number,
  page: ReaderPage,
  attempt: number,
  maxPixels: number,
): { value?: Loaded; error?: string } {
  const key = `${albumId}/${page.id}/${attempt}`;
  const [state, setState] = useState<{ key: string; value?: Loaded; error?: string }>({ key: "" });
  const read = useEffectEvent(async (live: () => boolean): Promise<[Loaded, () => void] | null> => {
    if (isFront(page)) return null;
    if (page.mime === "application/pdf") {
      // Load the reader while native code reads the file. A slow download
      // must not start a PDF worker if the listener has already moved on.
      const [{ openPdf }, blob] = await Promise.all([
        import("./pdf"),
        albumMaterial(albumId, page),
      ]);
      if (!live()) return null;
      const data = await blob.arrayBuffer();
      if (!live()) return null;
      const book = await openPdf(data, maxPixels);
      return [{ book }, book.close];
    }
    const blob = await albumMaterial(albumId, page);
    if (!live()) return null;
    if (page.mime === "text/plain") return [{ text: await blob.text() }, () => {}];
    const url = URL.createObjectURL(blob);
    return [{ image: url }, () => URL.revokeObjectURL(url)];
  });
  useEffect(() => {
    let live = true;
    let release: (() => void) | undefined;
    read(() => live).then(
      (result) => {
        if (!result) return;
        if (!live) return result[1]();
        release = result[1];
        setState({ key, value: result[0] });
      },
      (e: unknown) => {
        if (live) setState({ key, error: errorText(e) });
      },
    );
    return () => {
      live = false;
      release?.();
    };
  }, [key]);
  if (isFront(page)) return { value: { image: page.art } };
  return state.key === key ? state : {};
}

/** Draws one PDF page into its frame, again when the frame or zoom changes. */
function PdfSheet({
  book,
  sheet,
  zoom,
  label,
  onError,
}: {
  book: PdfBook;
  sheet: number;
  zoom: number;
  label: string;
  onError: (message: string) => void;
}) {
  const frame = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<{ width: number; height: number } | null>(null);
  const fail = useEffectEvent(onError);
  // The frame grows with the zoom, so its size says how sharp the page has to be.
  useEffect(() => {
    const el = frame.current;
    if (!el) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const read = () => setSize({ width: el.clientWidth, height: el.clientHeight });
    const first = requestAnimationFrame(read);
    const watch =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(() => {
            clearTimeout(timer);
            timer = setTimeout(read, 150);
          });
    watch?.observe(el);
    return () => {
      cancelAnimationFrame(first);
      clearTimeout(timer);
      watch?.disconnect();
    };
  }, []);
  useEffect(() => {
    if (!size?.width || !size.height) return;
    const stop = new AbortController();
    book.draw(sheet, size, stop.signal).then(
      (canvas) => {
        if (stop.signal.aborted) return;
        canvas.setAttribute("aria-hidden", "true");
        frame.current?.replaceChildren(canvas);
      },
      (e: unknown) => {
        if (!stop.signal.aborted) fail(errorText(e));
      },
    );
    return () => stop.abort();
  }, [book, sheet, size]);
  return (
    <div ref={frame} className="app-reader__pdf" role="img" aria-label={label} data-zoom={zoom} />
  );
}

/** The current page: a picture, liner notes or a PDF page. */
export function ReaderView({
  albumId,
  reader: r,
  page,
  zoom,
  maxPixels = 16_000_000,
  problem,
}: {
  albumId: number;
  reader: Reader;
  page: ReaderPage;
  zoom: number;
  maxPixels?: number;
  /** What to show instead of a page that can't be read. */
  problem: (message: string) => ReactNode;
}) {
  const { value, error } = useMaterial(albumId, page, r.attempt, maxPixels);
  // A file can arrive and still not be a picture or a readable page.
  const [broken, setBroken] = useState<{ key: string; message: string } | null>(null);
  const key = `${page.id}/${r.sheet}/${r.attempt}`;
  const message = error ?? (broken?.key === key ? broken.message : null);
  const tell = useEffectEvent(r.onProblem);
  const count = useEffectEvent(r.onSheets);
  useEffect(() => {
    if (message) tell();
  }, [message]);
  const book = value && "book" in value ? value.book : null;
  useEffect(() => {
    if (book) count(book.pages);
  }, [book]);
  if (message) return <>{problem(message)}</>;
  if (!value)
    return (
      <p role="status" className="app-reader__wait ta-secondary">
        Loading {page.label}…
      </p>
    );
  if ("text" in value) return <pre className="app-reader__notes">{value.text}</pre>;
  if ("image" in value)
    return (
      <img
        src={value.image}
        alt={page.label}
        draggable={false}
        onError={() => setBroken({ key, message: "This picture couldn’t be shown." })}
      />
    );
  return (
    <PdfSheet
      book={value.book}
      sheet={r.sheet}
      zoom={zoom}
      label={`${page.label}, page ${r.sheet} of ${r.sheets}`}
      onError={(m) => setBroken({ key, message: m })}
    />
  );
}

export const MAX_ZOOM = 5;
const clamp = (z: number) => Math.min(MAX_ZOOM, Math.max(1, z));

/** Zooming a scrolling frame around a point, which stays under the finger or cursor. */
export function useZoom(frame: RefObject<HTMLElement | null>, scope: string) {
  const [state, setState] = useState({ scope, zoom: 1 });
  const zoom = state.scope === scope ? state.zoom : 1;
  const anchor = useRef<{ x: number; y: number; rx: number; ry: number } | null>(null);
  const zoomTo = (next: number, point?: { x: number; y: number }) => {
    const el = frame.current;
    if (el) {
      const box = el.getBoundingClientRect();
      const x = point ? point.x - box.left : el.clientWidth / 2;
      const y = point ? point.y - box.top : el.clientHeight / 2;
      anchor.current = {
        x,
        y,
        rx: (el.scrollLeft + x) / (el.scrollWidth || 1),
        ry: (el.scrollTop + y) / (el.scrollHeight || 1),
      };
    }
    setState({ scope, zoom: clamp(next) });
  };
  useLayoutEffect(() => {
    const el = frame.current;
    const a = anchor.current;
    anchor.current = null;
    if (!el) return;
    if (!a) {
      el.scrollTo?.(0, 0);
      return;
    }
    el.scrollTo?.(a.rx * el.scrollWidth - a.x, a.ry * el.scrollHeight - a.y);
  }, [zoom, scope, frame]);
  return { zoom, zoomTo };
}
