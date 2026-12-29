/** Other editions of a server album, and a comparison with this one. */
import { useState } from "react";
import { Button, Dialog, EditionComparison, SelectField, editionFormat } from "@tonearm/design";
import { artUrl, errorText, type Album } from "./bridge";
import { editionNote, loadEditions } from "./editions";
import { useLibrarySource } from "./sources";
import { useLibraryData } from "./useLibraryData";

export function OtherEditions({
  albumId,
  mobile,
  onOpen,
}: {
  albumId: number;
  mobile: boolean;
  onOpen: (album: Album) => void;
}) {
  const library = useLibrarySource();
  // A failure means an older server or none; the album itself works either way.
  const { data } = useLibraryData(`editions/${albumId}`, () => loadEditions(albumId));
  const [comparing, setComparing] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  if (!data?.others.length) return null;
  const { others, preferredId } = data;
  const chosen = others.find((e) => e.album.id === comparing);
  const open = (id: number) => {
    setError(null);
    library.album(id).then(onOpen, (e: unknown) => setError(errorText(e)));
  };
  return (
    <section className="app-section" aria-labelledby="editions-title">
      <h2 id="editions-title" className="ta-title">
        Other editions
      </h2>
      {preferredId === albumId && <p className="ta-secondary">This is the preferred edition.</p>}
      {error && <p role="alert">{error}</p>}
      <ul className="app-editions" role="list">
        {others.map((e) => {
          const note = editionNote(e, preferredId);
          return (
            <li key={e.album.id}>
              <button
                type="button"
                className="app-folder"
                aria-label={`Open ${e.album.title}, ${[e.album.year, editionFormat(e.album), note].filter(Boolean).join(", ")}`}
                onClick={() => open(e.album.id)}
              >
                {e.album.artworkId != null ? (
                  <img className="app-folder__art" src={artUrl(e.album.artworkId, 96)} alt="" />
                ) : (
                  <span className="app-folder__art app-folder__art--empty" aria-hidden="true" />
                )}
                <span className="app-editions__text">
                  <span>{e.album.title}</span>
                  <span className="ta-secondary">
                    {[e.album.year, `${e.album.tracks.length} tracks`, editionFormat(e.album)]
                      .filter(Boolean)
                      .join(" · ")}
                  </span>
                </span>
                {note && <span className="ta-secondary">{note}</span>}
              </button>
              <Button
                size="sm"
                variant="ghost"
                aria-label={`Compare with ${e.album.title}, ${editionFormat(e.album)}`}
                onClick={() => setComparing(e.album.id)}
              >
                Compare
              </Button>
            </li>
          );
        })}
      </ul>
      <Dialog
        open={!!chosen}
        onClose={() => setComparing(null)}
        title="Compare editions"
        variant={mobile ? "sheet" : "dialog"}
        className="ta-dialog--wide"
      >
        {chosen && (
          <>
            {others.length > 1 && (
              <SelectField
                label="Compare with"
                className="app-edition-select"
                value={String(chosen.album.id)}
                onChange={(e) => setComparing(Number(e.target.value))}
                options={others.map((e) => ({
                  value: String(e.album.id),
                  label: [e.album.title, e.album.year, editionFormat(e.album)]
                    .filter(Boolean)
                    .join(" · "),
                }))}
              />
            )}
            <EditionComparison
              albums={[chosen.current, chosen.album]}
              preferredId={preferredId}
              artUrl={(id) => artUrl(id, 192)}
            />
          </>
        )}
      </Dialog>
    </section>
  );
}
