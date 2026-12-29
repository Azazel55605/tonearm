import { useState } from "react";
import { Disc3 } from "lucide-react";
import { Dialog, EditionComparison, editionFormat } from "@tonearm/design";
import { editionNote, loadEditions, type OtherEdition } from "../editions";
import { useTv } from "./context";
import { tvArt } from "./library";
import { useTvLoad } from "./parts";

/** Other editions of a server album: open one, or see it beside this one. */
export function TvEditions({ albumId }: { albumId: number }) {
  const { push } = useTv();
  const { data } = useTvLoad(() => loadEditions(albumId), `editions-${albumId}`);
  const [open, setOpen] = useState(false);
  const [chosen, setChosen] = useState<OtherEdition | null>(null);
  const [comparing, setComparing] = useState(false);
  if (!data?.others.length) return null;
  const { others, preferredId } = data;
  const show = (edition: OtherEdition | null) => {
    setComparing(false);
    setChosen(edition);
    setOpen(true);
  };
  const facts = (e: OtherEdition) =>
    [e.album.year, editionFormat(e.album), editionNote(e, preferredId)].filter(Boolean).join(" · ");
  return (
    <>
      <button
        type="button"
        id="tv-collection-editions"
        className="tv-pill"
        onClick={() => show(null)}
      >
        <Disc3 aria-hidden="true" size={20} />
        Other editions
      </button>
      <Dialog
        open={open}
        onClose={() => setOpen(false)}
        title={comparing ? "Compare editions" : (chosen?.album.title ?? "Other editions")}
        className={comparing ? "tv-menu tv-menu--wide" : "tv-menu"}
      >
        {open && comparing && chosen ? (
          <div className="tv-editions">
            <EditionComparison
              albums={[chosen.current, chosen.album]}
              preferredId={preferredId}
              artUrl={(id) => tvArt(id)}
              rowStops
            />
          </div>
        ) : open && chosen ? (
          <div className="tv-menu__actions" key="edition">
            <p className="tv-hint">{facts(chosen)}</p>
            <button
              type="button"
              className="tv-menu__item"
              data-tv-default
              onClick={() => {
                setOpen(false);
                push({
                  name: "collection",
                  collection: { kind: "album", id: chosen.album.id },
                  header: {
                    title: chosen.album.title,
                    subtitle: chosen.album.artist,
                    artworkId: chosen.album.artworkId,
                  },
                });
              }}
            >
              Open album
            </button>
            <button type="button" className="tv-menu__item" onClick={() => setComparing(true)}>
              Compare with this album
            </button>
          </div>
        ) : open ? (
          <div className="tv-menu__actions" key="list">
            {others.map((e, i) => (
              <button
                key={e.album.id}
                type="button"
                className="tv-menu__item tv-saved-queue"
                data-tv-default={i === 0 || undefined}
                onClick={() => show(e)}
              >
                <span>{e.album.title}</span>
                <span className="tv-choice__detail">{facts(e)}</span>
              </button>
            ))}
          </div>
        ) : null}
      </Dialog>
    </>
  );
}
