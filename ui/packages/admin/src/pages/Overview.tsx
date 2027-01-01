import { useEffect, useState, type ReactNode } from "react";
import { TriangleAlert } from "lucide-react";
import { AlbumCard, AlbumGrid, Artwork, Glass, LevelMeter, StatusBadge } from "@tonearm/design";
import versions from "../../../../../versions.json";
import { FilePath } from "../FilePath";
import type { Page } from "../usePage";
import { api, formatBytes, formatDate, formatHours } from "../api";
import { fetchHealth, type HealthState } from "../health";
import { providerNames } from "./Providers";

const STREAMS_EVERY = 5000;
const DAY = 86_400;

/** What each part of the page shows. Null means it couldn't be read; the rest still works. */
const sources = {
  stats: () => api.stats(),
  scans: () => api.scans(),
  streams: () => api.streams(),
  roots: () => api.roots(),
  findings: () => api.health({ groupBy: "severity", limit: 1 }),
  moves: () => api.moves(),
  online: () => api.enrichment(),
  backups: () => api.backups(),
  receivers: () => api.castDevices(),
  users: () => api.users(),
  providers: () => api.providers(),
  recent: () => api.albums("added", 0, 12),
};
type Sources = typeof sources;
type Data = { [K in keyof Sources]?: Awaited<ReturnType<Sources[K]>> | null };

function useOverview() {
  const [data, setData] = useState<Data>({});
  const [now] = useState(() => Date.now() / 1000);
  useEffect(() => {
    let live = true;
    const read = (key: keyof Sources) =>
      sources[key]().then(
        (value) => live && setData((d) => ({ ...d, [key]: value })),
        () => live && setData((d) => ({ ...d, [key]: d[key] ?? null })),
      );
    for (const key of Object.keys(sources) as (keyof Sources)[]) void read(key);
    const timer = window.setInterval(() => {
      if (!document.hidden) void read("streams");
    }, STREAMS_EVERY);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, []);
  return { ...data, now };
}

const count = (n: number, one: string, many = `${one}s`) =>
  `${n.toLocaleString()} ${n === 1 ? one : many}`;

/** One subject: a headline, some detail and the way to its page. */
function Card<T>({
  label,
  data,
  link,
  alert = false,
  children,
}: {
  label: string;
  /** Something here wants an admin: an icon and a stronger edge set it apart. */
  alert?: boolean;
  data: T | null | undefined;
  link?: { text: string; go: () => void };
  children: (data: T) => ReactNode;
}) {
  return (
    <Glass as="section" className="admin-card" aria-label={label} data-alert={alert || undefined}>
      <span className="ta-label admin-card__label">
        {alert && <TriangleAlert size={16} aria-hidden="true" />}
        {label}
      </span>
      {data === undefined ? (
        <p className="ta-secondary">Loading…</p>
      ) : data === null ? (
        <p className="ta-secondary">This couldn’t be loaded.</p>
      ) : (
        children(data)
      )}
      {link && (
        <button type="button" className="admin-link" onClick={link.go}>
          {link.text}
        </button>
      )}
    </Glass>
  );
}

export function Overview({ onGo }: { onGo: (page: Page) => void }) {
  const [health, setHealth] = useState<HealthState>({ kind: "loading" });
  const d = useOverview();
  useEffect(() => {
    let live = true;
    void fetchHealth().then((h) => live && setHealth(h));
    return () => {
      live = false;
    };
  }, []);

  const { stats } = d;
  const missing = d.roots?.filter((r) => !r.available).length ?? 0;
  const review = d.online?.reviewCount ?? 0;
  const moved = d.moves?.moves.length ?? 0;
  const attention: { text: string; page: Page }[] = [
    ...(missing
      ? [{ text: `${count(missing, "library folder")} not found`, page: "scans" as const }]
      : []),
    ...(d.backups?.schedule.lastError || d.backups?.directoryError
      ? [{ text: "The last backup failed", page: "settings" as const }]
      : []),
    ...(moved ? [{ text: `${count(moved, "moved file")} to review`, page: "scans" as const }] : []),
    ...(stats?.filesWithErrors
      ? [
          {
            text: `${count(stats.filesWithErrors, "file")} couldn’t be read`,
            page: "library" as const,
          },
        ]
      : []),
    ...(d.findings?.findings
      ? [
          {
            text: `${count(d.findings.findings, "library health finding")}`,
            page: "library" as const,
          },
        ]
      : []),
    ...(review
      ? [
          {
            text: `${count(review, "album match", "album matches")} to review`,
            page: "scans" as const,
          },
        ]
      : []),
  ];
  // Only say all is well once everything that could disagree has answered.
  const checks = [d.roots, d.backups, d.moves, stats, d.findings, d.online];
  const checked = checks.some((c) => c === undefined)
    ? undefined
    : checks.every((c) => c === null)
      ? null
      : attention;

  const covers = (d.recent?.items ?? []).flatMap((a) => (a.artwork ? [a.artwork.url] : []));
  return (
    <div className="admin-stack admin-overview">
      {covers.length > 3 && (
        <div className="admin-overview__covers" aria-hidden="true">
          {covers.slice(0, 8).map((url) => (
            <img key={url} src={`${url}?size=256`} alt="" loading="lazy" decoding="async" />
          ))}
        </div>
      )}
      {stats?.tracks === 0 ? (
        <Glass as="section" className="admin-card" aria-label="Library">
          <p className="ta-title">No music yet</p>
          <p className="ta-secondary">Add a library folder, then scan it.</p>
          <button type="button" className="admin-link" onClick={() => onGo("scans")}>
            Add a library folder
          </button>
        </Glass>
      ) : (
        stats && (
          <Glass as="section" aria-label="Library">
            <dl className="admin-totals">
              {[
                ["Albums", stats.albums.toLocaleString()],
                ["Tracks", stats.tracks.toLocaleString()],
                ["Artists", stats.artists.toLocaleString()],
                ["Playing time", formatHours(stats.durationMs)],
                ["Storage", formatBytes(stats.sizeBytes)],
              ].map(([name, value]) => (
                <div key={name}>
                  <dt>{name}</dt>
                  <dd>{value}</dd>
                </div>
              ))}
            </dl>
          </Glass>
        )
      )}
      <div className="admin-grid">
        <Card
          label="Now streaming"
          data={d.streams}
          link={{ text: "See streams", go: () => onGo("streaming") }}
        >
          {(streams) => (
            <>
              <p className="ta-title">
                {streams.length ? count(streams.length, "stream") : "Nobody is listening"}
              </p>
              {streams.length > 0 && (
                <ul className="admin-card__list" role="list">
                  {streams.slice(0, 3).map((s) => (
                    <li key={s.id} className="admin-stream" data-state={s.state}>
                      <Artwork
                        src={s.track.artUrl}
                        seed={`${s.track.artist} — ${s.track.album}`}
                        alt=""
                        size={48}
                      />
                      <span className="admin-stream__text">
                        <span>{s.track.title}</span>
                        <span className="ta-secondary">
                          {s.user} · {s.castTo ?? s.client.device}
                          {s.state === "paused" && " · Paused"}
                        </span>
                        <span className="ta-session__progress" aria-hidden="true">
                          <span
                            style={{
                              width: `${s.track.durationSec ? Math.min(100, (s.positionSec / s.track.durationSec) * 100) : 0}%`,
                            }}
                          />
                        </span>
                      </span>
                      {s.state === "playing" && <LevelMeter />}
                    </li>
                  ))}
                </ul>
              )}
            </>
          )}
        </Card>
        <Card label="Needs attention" data={checked} alert={!!checked?.length}>
          {(items) =>
            items.length === 0 ? (
              <>
                <p className="ta-title">Nothing right now</p>
                <p className="ta-secondary">
                  Problems with folders, files and backups show up here.
                </p>
              </>
            ) : (
              <ul className="admin-card__list" role="list">
                {items.map((i) => (
                  <li key={i.text}>
                    <button type="button" className="admin-link" onClick={() => onGo(i.page)}>
                      {i.text}
                    </button>
                  </li>
                ))}
              </ul>
            )
          }
        </Card>
        <Card
          label="Last scan"
          data={d.scans}
          link={{ text: "See scans", go: () => onGo("scans") }}
        >
          {([scan]) =>
            !scan ? (
              <p className="ta-title">No scans yet</p>
            ) : (
              <>
                <p className="ta-title">{scanStatusText(scan)}</p>
                <p className="ta-secondary">
                  {formatDate(scan.startedAt)} · {count(scan.filesFound, "file")} found
                </p>
              </>
            )
          }
        </Card>
        <Card
          label="Library folders"
          data={d.roots}
          link={{ text: "Manage folders", go: () => onGo("scans") }}
        >
          {(roots) => (
            <>
              <p className="ta-title">{count(roots.length, "folder")}</p>
              <ul className="admin-card__list" role="list">
                {roots.slice(0, 3).map((r) => (
                  <li key={r.id}>
                    <FilePath className="ta-data" path={r.path} />
                    <span className="ta-secondary">
                      {r.available ? count(r.trackCount, "track") : "Not found on the server"}
                    </span>
                  </li>
                ))}
              </ul>
            </>
          )}
        </Card>
        <Card
          label="Cast receivers"
          data={d.receivers}
          link={{ text: "Manage receivers", go: () => onGo("receivers") }}
        >
          {(list) => {
            const on = list.filter((r) => r.status !== "offline").length;
            const active = list.filter((r) => r.active).length;
            return (
              <>
                <p className="ta-title">{count(list.length, "receiver")}</p>
                {list.length > 0 && (
                  <p className="ta-secondary">
                    {on} online · {active} playing
                  </p>
                )}
              </>
            );
          }}
        </Card>
        <Card label="Users" data={d.users} link={{ text: "Manage users", go: () => onGo("users") }}>
          {(users) => (
            <>
              <p className="ta-title">{count(users.length, "account")}</p>
              <p className="ta-secondary">
                {users.filter((u) => u.lastSeenAt && d.now - u.lastSeenAt < DAY).length} active in
                the last 24 hours
              </p>
            </>
          )}
        </Card>
        <Card
          label="Backups"
          data={d.backups}
          link={{ text: "Manage backups", go: () => onGo("settings") }}
        >
          {({ schedule, snapshots, nextAt }) => (
            <>
              <p className="ta-title">
                {schedule.lastSuccess ? formatDate(schedule.lastSuccess) : "No backup yet"}
              </p>
              <p className="ta-secondary">
                {count(snapshots.length, "snapshot")} ·{" "}
                {nextAt === null
                  ? "Next one not scheduled"
                  : nextAt === 0
                    ? "Next one within a minute"
                    : `Next ${formatDate(nextAt)}`}
              </p>
            </>
          )}
        </Card>
        <Card
          label="Online metadata"
          data={d.online}
          link={{ text: "Metadata settings", go: () => onGo("scans") }}
        >
          {(m) => (
            <>
              <p className="ta-title">{count(m.matched, "album")} matched</p>
              <p className="ta-secondary">
                {count(m.covers, "cover")} · {m.lyrics.toLocaleString()} lyrics
                {m.pending > 0 && ` · ${m.pending.toLocaleString()} waiting`}
              </p>
            </>
          )}
        </Card>
        <Card
          label="Providers"
          data={d.providers}
          link={{ text: "Manage providers", go: () => onGo("providers") }}
        >
          {(list) => {
            const on = list.filter((p) => p.enabled && p.configured);
            return (
              <>
                <p className="ta-title">{on.length ? `${on.length} on` : "All off"}</p>
                <p className="ta-secondary">
                  {on.map((p) => providerNames[p.provider]).join(", ") ||
                    "Radio, streaming services and public archives."}
                </p>
              </>
            );
          }}
        </Card>
        <Glass as="section" className="admin-card" aria-label="Server" aria-live="polite">
          <span className="ta-label">Server</span>
          {health.kind === "loading" && <p className="ta-secondary">Checking…</p>}
          {health.kind === "ok" && (
            <>
              <p className="ta-title">Running</p>
              <p className="ta-data ta-secondary">
                Server {health.health.version} · Web {versions.web}
              </p>
            </>
          )}
          {health.kind === "error" && (
            <>
              <StatusBadge status="problem" label="Not reachable" />
              <p className="ta-secondary">{health.message}</p>
            </>
          )}
        </Glass>
      </div>
      {d.recent && d.recent.items.length > 0 && (
        <section className="admin-stack admin-recent" aria-labelledby="recently-added">
          <h2 id="recently-added" className="ta-title">
            Recently added
          </h2>
          <AlbumGrid label="Recently added">
            {d.recent.items.map((a) => (
              <AlbumCard
                key={a.id}
                title={a.title}
                artist={a.artist.name}
                artUrl={a.artwork ? `${a.artwork.url}?size=256` : undefined}
                onOpen={() => onGo("library")}
              />
            ))}
          </AlbumGrid>
        </section>
      )}
    </div>
  );
}

export function scanStatusText(j: {
  status: string;
  added: number;
  updated: number;
  removed: number;
}) {
  switch (j.status) {
    case "running":
      return "Scanning…";
    case "failed":
      return "Failed";
    case "cancelled":
      return "Stopped";
    default: {
      const parts = [
        j.added && `${j.added} added`,
        j.updated && `${j.updated} updated`,
        j.removed && `${j.removed} removed`,
      ].filter(Boolean);
      return parts.length ? parts.join(", ") : "No changes";
    }
  }
}
