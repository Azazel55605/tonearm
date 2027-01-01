import { useEffect, useState } from "react";
import { Button, Checkbox, Glass, SelectField, TextField } from "@tonearm/design";
import { AcoustidSettings } from "./Acoustid";
import {
  api,
  type AlbumMatch,
  type EnrichmentSummary,
  type MatchAction,
  type OnlineSources,
} from "../api";

const labels = {
  pending: "No MusicBrainz match yet.",
  matched: "Matched automatically.",
  selected: "Using your selection.",
  review: "Choose an edition to fill missing details.",
  ignored: "Using local album details and artwork only.",
  missing: "No matching release found.",
  retry: "MusicBrainz was unavailable. Tonearm will try again.",
};

function MatchEditor({
  match,
  onChange,
}: {
  match: AlbumMatch;
  onChange: (result: AlbumMatch) => void;
}) {
  const [choice, setChoice] = useState("");
  const [manual, setManual] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const custom = !match.candidates.length || choice === "custom";
  const releaseId = custom
    ? manual
        .trim()
        .replace(/^https:\/\/musicbrainz\.org\/release\//i, "")
        .replace(/\/$/, "")
    : choice;
  const save = async (action: MatchAction) => {
    setBusy(true);
    setError("");
    try {
      onChange(await api.setAlbumMatch(match.albumId, action));
      setChoice("");
      setManual("");
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="admin-stack">
      <p className="ta-secondary">
        {labels[match.status]}{" "}
        {match.releaseId && (
          <a
            href={`https://musicbrainz.org/release/${match.releaseId}`}
            target="_blank"
            rel="noreferrer"
          >
            View release
          </a>
        )}
        {match.coverSource &&
          (match.coverSource.includes("/release-group/")
            ? " · Cover from the release group"
            : " · Cover from this release")}
      </p>
      {match.candidates.length > 0 && (
        <SelectField
          label="MusicBrainz release"
          value={choice}
          disabled={busy}
          onChange={(e) => setChoice(e.target.value)}
          options={[
            { value: "", label: "Choose an edition…" },
            ...match.candidates.map((c) => ({
              value: c.id,
              label: [
                c.artist,
                c.title,
                c.date,
                c.country,
                c.format,
                c.tracks && `${c.tracks} tracks`,
                c.note,
              ]
                .filter(Boolean)
                .join(" · "),
            })),
            { value: "custom", label: "Enter a different release ID…" },
          ]}
        />
      )}
      {custom && (
        <TextField
          label="MusicBrainz release ID or link"
          disabled={busy}
          value={manual}
          onChange={(e) => setManual(e.target.value)}
        />
      )}
      <div className="admin-row admin-row--start">
        <Button
          disabled={busy || !releaseId}
          onClick={() => void save({ action: "select", releaseId })}
        >
          Use this release
        </Button>
        {!custom && choice && (
          <a href={`https://musicbrainz.org/release/${choice}`} target="_blank" rel="noreferrer">
            Preview on MusicBrainz
          </a>
        )}
        {match.status !== "ignored" && (
          <Button variant="ghost" disabled={busy} onClick={() => void save({ action: "ignore" })}>
            Use local album only
          </Button>
        )}
        {match.status !== "review" && (
          <Button variant="ghost" disabled={busy} onClick={() => void save({ action: "retry" })}>
            Reset to automatic
          </Button>
        )}
      </div>
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

export function AlbumLookup({ id, onChanged }: { id: number; onChanged: () => void }) {
  const [match, setMatch] = useState<AlbumMatch>();
  const [error, setError] = useState("");
  return (
    <details
      className="admin-lookup"
      onToggle={(e) => {
        if (e.currentTarget.open) {
          setError("");
          void api.albumMatch(id).then(setMatch, (e: Error) => setError(e.message));
        }
      }}
    >
      <summary>Online album details</summary>
      {match && (
        <MatchEditor
          match={match}
          onChange={(result) => {
            setMatch(result);
            onChanged();
          }}
        />
      )}
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
    </details>
  );
}

const sources = [
  [
    "musicBrainz",
    "MusicBrainz",
    "Find missing years, genres, track numbers and IDs using release IDs or album and artist names.",
  ],
  [
    "coverArt",
    "Cover Art Archive",
    "Find missing covers by release ID. Enable MusicBrainz to find IDs and alternate covers from the same release group.",
  ],
  [
    "lrclib",
    "LRCLIB",
    "Look up missing lyrics by title, artist, album and duration when requested.",
  ],
] as const;

export function OnlineMetadata({ onChange }: { onChange?: () => void } = {}) {
  const [data, setData] = useState<EnrichmentSummary>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const refresh = async (options?: OnlineSources) => {
    setError("");
    setBusy(true);
    try {
      setData(await (options ? api.setEnrichment(options) : api.enrichment()));
      if (options) onChange?.();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };
  useEffect(() => {
    let live = true;
    api.enrichment().then(
      (value) => {
        if (live) setData(value);
      },
      (e: Error) => {
        if (live) setError(e.message);
      },
    );
    return () => {
      live = false;
    };
  }, []);
  useEffect(() => {
    if (busy || !data?.pending) return;
    let live = true;
    const timer = window.setTimeout(() => {
      if (!document.hidden) {
        void api.enrichment().then(
          (next) => {
            if (live) setData((current) => (current === data ? next : current));
          },
          () => {},
        );
      }
    }, 10000);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [busy, data]);
  return (
    <Glass as="section" className="admin-panel" aria-labelledby="online-title">
      <div className="admin-row">
        <h2 className="ta-title" id="online-title">
          Online metadata
        </h2>
        <Button variant="ghost" disabled={busy} onClick={() => void refresh()}>
          Refresh results
        </Button>
      </div>
      <p className="ta-secondary">
        The server sends the details below to each service you enable. Local tags, covers and lyrics
        take priority. Your music files stay unchanged.
      </p>
      {data && (
        <>
          {sources.map(([key, label, hint]) => (
            <Checkbox
              key={key}
              label={label}
              hint={hint}
              disabled={busy}
              checked={data.settings[key]}
              onChange={(e) => void refresh({ ...data.settings, [key]: e.target.checked })}
            />
          ))}
          <AcoustidSettings />
          <p className="ta-secondary" role="status">
            {data.matched} matched albums · {data.covers} covers · {data.lyrics} tracks with lyrics
            {data.pending > 0 &&
              ` · Checking ${data.pending} more ${data.pending === 1 ? "album" : "albums"}…`}
          </p>
          {data.settings.musicBrainz && data.reviewCount > 0 && (
            <details className="admin-lookup">
              <summary>Review matches ({data.reviewCount})</summary>
              {data.review.map((match) => (
                <details key={match.albumId} className="admin-lookup">
                  <summary>
                    {match.artist} · {match.title}
                  </summary>
                  <MatchEditor match={match} onChange={() => void refresh()} />
                </details>
              ))}
              {data.reviewCount > data.review.length && (
                <p className="ta-secondary">More albums will appear as you review these.</p>
              )}
            </details>
          )}
        </>
      )}
      {error && (
        <p role="alert" className="admin-error">
          {error}
        </p>
      )}
    </Glass>
  );
}
