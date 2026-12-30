/** Keeps an album's extra artwork, booklets and notes beside its downloaded music. */
import { RotateCw } from "lucide-react";
import { Button, Checkbox } from "@tonearm/design";
import { formatSize, useDownloadStore, useDownloads, type DownloadSnapshot } from "./downloads";

const LABEL = "Keep artwork & booklets offline";

export function materialsText(pack: NonNullable<DownloadSnapshot["materials"]>[number]): string {
  const saved = pack.count
    ? `${pack.count.toLocaleString()} ${pack.count === 1 ? "page" : "pages"} saved · ${formatSize(pack.bytes)}`
    : "";
  if (pack.waiting) return [saved, "Waiting to save the rest"].filter(Boolean).join(" · ");
  if (pack.error) return saved;
  return saved || "This album has no extra pages to save.";
}

export function KeepMaterials({ albumId, title }: { albumId: number; title: string }) {
  const store = useDownloadStore();
  const pack = useDownloads().materials?.[albumId];
  const set = (on: boolean) =>
    void store.setAlbumMaterials(albumId, on).catch((e: unknown) => store.problem(e));
  return (
    <div className="app-dl-materials" role="group" aria-label={`Extras of ${title}`}>
      <Checkbox
        label={LABEL}
        checked={!!pack}
        hint={
          pack
            ? materialsText(pack) || undefined
            : "Also saves back covers, scans, notes and PDFs. The cover and credits are always saved."
        }
        onChange={(e) => set(e.target.checked)}
      />
      {pack?.error && (
        <p className="app-dl-materials__problem ta-secondary" role="alert">
          Couldn’t save every page. {pack.error}{" "}
          <Button
            size="sm"
            variant="ghost"
            icon={<RotateCw size={14} />}
            aria-label={`Try saving the extras of ${title} again`}
            onClick={() => set(true)}
          >
            Try again
          </Button>
        </p>
      )}
    </div>
  );
}

/** The same switch on an album's page, once any of its server tracks is downloaded or queued. */
export function AlbumExtras({
  albumId,
  title,
  trackIds,
}: {
  albumId: number;
  title: string;
  trackIds: number[];
}) {
  const s = useDownloads();
  if (albumId < 0) return null;
  const own = new Set(trackIds);
  if (!s.materials?.[albumId] && !s.entries.some((e) => e.tracks.some((t) => own.has(t.id))))
    return null;
  return <KeepMaterials albumId={albumId} title={title} />;
}
