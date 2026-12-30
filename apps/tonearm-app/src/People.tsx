/** The page of a credited person: their recordings and, once confirmed, their profile. */
import { useEffect, useRef, useState } from "react";
import { ArrowLeft, Play } from "lucide-react";
import {
  Button,
  Glass,
  TrackList,
  creditRole,
  groupCredits,
  type PersonProfile,
} from "@tonearm/design";
import { personRecordings, type PersonRecordings } from "./albumMaterials";
import { CopyLink } from "./Attribution";
import type { PersonRef } from "./AlbumCredits";
import { artUrl, errorText, type Track } from "./bridge";
import { useDownloadMarks } from "./downloads";
import { useItemMenu } from "./ItemMenu";
import { useFavourites } from "./listening";
import { Head, Problem, trackRows } from "./screens";

const sentence = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
const years = (begin: string | null, end: string | null) =>
  begin || end ? `${begin ?? "?"}${end ? `–${end}` : " onwards"}` : null;

/** The other end of a relationship: a band's "member of band" links are its members. */
const relation = (r: PersonProfile["relationships"][number]) =>
  r.type === "member of band" && r.direction === "backward" ? "Members" : sentence(r.type);

function Profile({ profile: p }: { profile: PersonProfile }) {
  const relations = new Map<string, PersonProfile["relationships"]>();
  for (const r of p.relationships)
    relations.set(relation(r), [...(relations.get(relation(r)) ?? []), r]);
  const facts: [string, string | null][] = [
    ["Known as", p.name],
    ["About", p.disambiguation],
    ["Type", p.type],
    ["From", p.area ?? p.country],
    [p.type === "Group" ? "Active" : "Born", p.type === "Group" ? years(p.begin, p.end) : p.begin],
    ["Died", p.type === "Group" ? null : p.end],
  ];
  return (
    <Glass as="section" className="app-person__profile ta-details" aria-labelledby="person-profile">
      <h2 id="person-profile" className="ta-title">
        Profile
      </h2>
      <dl>
        {facts.map(
          ([term, value]) =>
            value && (
              <div className="ta-details__row" key={term}>
                <dt>{term}</dt>
                <dd>{value}</dd>
              </div>
            ),
        )}
        {[...relations].map(([term, list]) => (
          <div className="ta-details__row" key={term}>
            <dt>{term}</dt>
            <dd>
              <ul className="app-person__related" role="list">
                {list.map((r, i) => (
                  <li key={`${r.artist.id}-${i}`}>
                    {r.artist.name}{" "}
                    <span className="ta-secondary">
                      {[years(r.begin, r.end), ...r.attributes].filter(Boolean).join(", ")}
                    </span>
                  </li>
                ))}
              </ul>
            </dd>
          </div>
        ))}
      </dl>
      <p className="ta-secondary">From MusicBrainz.</p>
      <div className="app-attribution__links">
        <CopyLink url={p.sourceUrl} label="Copy MusicBrainz link" />
        {p.links.map((l) => (
          <CopyLink key={l.type + l.url} url={l.url} label={`Copy link: ${l.type}`} />
        ))}
      </div>
    </Glass>
  );
}

const PAGE = 100;
const MOST = 500;

/** Recordings in library order, split where the album changes. */
function byAlbum(tracks: Track[]): Track[][] {
  const groups = new Map<number, Track[]>();
  for (const t of tracks) {
    const group = groups.get(t.album.id);
    if (group) group.push(t);
    else groups.set(t.album.id, [t]);
  }
  return [...groups.values()];
}

export function PersonScreen({
  person,
  currentId,
  onPlay,
  onQueue,
  onOpenAlbum,
  onBack,
}: {
  person: PersonRef;
  currentId: number | null;
  onPlay: (tracks: Track[], start: number) => void;
  onQueue?: ((tracks: Track[], where: "next" | "end") => void) | undefined;
  onOpenAlbum: (track: Track) => void;
  onBack: () => void;
}) {
  const menu = useItemMenu();
  const marks = useDownloadMarks();
  const favourites = useFavourites();
  const [data, setData] = useState<PersonRecordings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const live = useRef(true);
  const { source, id } = person;
  useEffect(() => {
    let current = true;
    live.current = true;
    personRecordings(source, id, 0, PAGE).then(
      (d) => current && setData(d),
      (e: unknown) => current && setError(errorText(e)),
    );
    return () => {
      current = false;
      live.current = false;
    };
  }, [source, id]);

  const run = (work: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    work()
      .catch((e: unknown) => live.current && setError(errorText(e)))
      .finally(() => live.current && setBusy(false));
  };
  const more = () =>
    run(async () => {
      if (!data) return;
      const next = await personRecordings(source, id, data.items.length, PAGE);
      if (!live.current) return;
      // The offline catalogue contains only saved recordings. Its offsets are different.
      if (Boolean(next.offline) !== Boolean(data.offline)) {
        const first = await personRecordings(source, id, 0, PAGE);
        if (live.current) setData(first);
        return;
      }
      const known = new Set(data.items.map((t) => t.id));
      setData({ ...next, items: [...data.items, ...next.items.filter((t) => !known.has(t.id))] });
    });
  const playAll = () =>
    run(async () => {
      if (!data) return;
      const all =
        data.items.length < Math.min(data.total, MOST)
          ? (await personRecordings(source, id, 0, MOST)).items
          : data.items;
      if (live.current && all.length) onPlay(all.slice(0, MOST), 0);
    });
  const roles = (t: Track) =>
    groupCredits((t.credits ?? []).filter((c) => c.personId === id))
      .map((g) => {
        const note = g.people.map((p) => p.note).join(", ");
        return note ? `${creditRole(g.role)} (${note})` : creditRole(g.role);
      })
      .join(", ");
  const total = data?.total ?? 0;
  return (
    <>
      <Button variant="ghost" icon={<ArrowLeft size={16} />} onClick={onBack} className="app-back">
        Back
      </Button>
      <Head label="Credits" title={data?.name ?? person.name}>
        {data && (
          <p className="ta-secondary">
            {total.toLocaleString()} {total === 1 ? "recording" : "recordings"}
            {data.offline ? " saved on this device" : ""}
          </p>
        )}
      </Head>
      {error && <Problem message={error} />}
      {!data && !error && (
        <p role="status" className="ta-secondary">
          Loading recordings…
        </p>
      )}
      {data && (
        <div className="app-person" data-profile={data.profile ? "" : undefined}>
          <div className="app-person__recordings">
            {data.items.length > 0 && (
              <Button
                variant="primary"
                icon={<Play size={16} />}
                disabled={busy}
                onClick={playAll}
                className="app-person__play"
              >
                {total > MOST ? `Play the first ${MOST}` : "Play all"}
              </Button>
            )}
            {byAlbum(data.items).map((tracks) => {
              const [first] = tracks;
              if (!first) return null;
              const { album, albumArtist, year, artworkId } = first;
              return (
                <section key={album.id} aria-label={album.name}>
                  <button
                    type="button"
                    className="app-folder"
                    aria-label={`Open ${album.name} by ${albumArtist.name}`}
                    onClick={() => onOpenAlbum(first)}
                  >
                    {artworkId !== null ? (
                      <img className="app-folder__art" src={artUrl(artworkId, 96)} alt="" />
                    ) : (
                      <span className="app-folder__art app-folder__art--empty" aria-hidden="true" />
                    )}
                    <span className="app-editions__text">
                      <span>{album.name}</span>
                      <span className="ta-secondary">
                        {[albumArtist.name, year].filter(Boolean).join(" · ")}
                      </span>
                    </span>
                  </button>
                  <TrackList label={`Recordings on ${album.name}`}>
                    {trackRows(
                      tracks,
                      currentId,
                      (i) => onPlay(tracks, i),
                      (t, i) => t.trackNumber ?? i + 1,
                      onQueue,
                      false,
                      menu,
                      marks,
                      favourites,
                      roles,
                    )}
                  </TrackList>
                </section>
              );
            })}
            {data.items.length < total && (
              <Button disabled={busy} onClick={more}>
                Show more recordings
              </Button>
            )}
          </div>
          {data.profile && <Profile profile={data.profile} />}
        </div>
      )}
    </>
  );
}
