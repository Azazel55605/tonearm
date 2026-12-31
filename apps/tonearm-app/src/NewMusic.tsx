/** New music: what scans added, grouped by arrival, and the settings for it. */
import { useEffect, useId, useState, type ReactNode } from "react";
import { CheckCheck, ChevronDown, Inbox as InboxIcon } from "lucide-react";
import { Button, Checkbox, EmptyState, Glass, TrackList, trackCount } from "@tonearm/design";
import { errorText, type Track } from "./bridge";
import { useDownloadMarks } from "./downloads";
import { useItemMenu } from "./ItemMenu";
import { dayLabel, timeOfDay, useFavourites } from "./listening";
import type { Digest, Inbox } from "./personal";
import { useKeyed, usePersonal, useProblem, type PersonalApi } from "./personalTools";
import type { PlaylistScope } from "./playlists";
import { Head, Problem, trackRows } from "./screens";
import { NEEDS_SERVER } from "./sources";

/** The newest arrivals. Read again after a scan, on coming back to the app and after a change. */
export function useInbox(scope: PlaylistScope, scans: number) {
  const tools = usePersonal();
  const api = tools?.api(scope) ?? null;
  const inbox = useKeyed(
    api ? `inbox/${scope}` : null,
    () => (api as PersonalApi).inbox(),
    // Both only ever rise, so their sum changes with either.
    (tools?.version ?? 0) + scans,
  );
  const { reload } = inbox;
  useEffect(() => {
    const back = () => {
      if (!document.hidden) reload();
    };
    document.addEventListener("visibilitychange", back);
    return () => document.removeEventListener("visibilitychange", back);
  }, [reload]);
  return inbox;
}

export type InboxState = ReturnType<typeof useInbox>;

export const unreadText = (inbox: Inbox | null) =>
  inbox?.unread ? `${inbox.unread.toLocaleString()} new` : undefined;

/** Newest first, each group once; the later copy wins, as a running scan makes groups grow. */
export function mergeGroups(older: readonly Digest[], newest: readonly Digest[]) {
  const all = new Map<number, Digest>();
  for (const g of [...older, ...newest]) all.set(g.first, g);
  return [...all.values()].sort((a, b) => b.last - a.last);
}

interface TrackActions {
  currentId: number | null;
  onPlay: (tracks: Track[], start: number) => void;
  onQueue: (tracks: Track[], where: "next" | "end") => void;
}

export function InboxScreen({
  scope,
  inbox,
  picker,
  onSettings,
  ...play
}: TrackActions & {
  scope: PlaylistScope;
  inbox: InboxState;
  picker?: ReactNode;
  onSettings: () => void;
}) {
  const tools = usePersonal();
  const api = tools?.api(scope) ?? null;
  const problem = useProblem();
  const { data, error } = inbox;
  // Pages before the newest one, for the folders they were read with.
  const sources = JSON.stringify(data?.roots ?? null);
  const [older, setOlder] = useState<{
    sources: string;
    groups: Digest[];
    next: number | null;
  } | null>(null);
  const [busy, setBusy] = useState(false);
  const paged = older?.sources === sources ? older : null;
  const groups = mergeGroups(paged?.groups ?? [], data?.entries ?? []);
  const next = paged ? paged.next : (data?.next ?? null);
  const more = () => {
    if (!api || next === null) return;
    setBusy(true);
    api
      .inbox(next)
      .then(
        (page) => setOlder({ sources, groups: mergeGroups(page.entries, groups), next: page.next }),
        (e: unknown) => problem("Couldn't load older music", e),
      )
      .finally(() => setBusy(false));
  };
  const read = (through: number) => {
    if (!api || !data) return;
    // Shown at once; the reload brings the server's count.
    const left = groups.filter((g) => g.last > through).reduce((sum, g) => sum + g.unread, 0);
    inbox.set({ ...data, readThrough: Math.max(data.readThrough, through), unread: left });
    api
      .markRead(through)
      .catch((e: unknown) => problem("Couldn't mark this as read", e))
      .finally(() => tools?.changed());
  };
  const newest = groups[0];
  return (
    <>
      <div className="app-library-head app-you-head">
        <div className="app-library-head__title">
          <Head title="New music" />
          {picker}
        </div>
        <div className="app-library-head__tools">
          <Button
            icon={<CheckCheck size={16} />}
            disabled={!api || !data?.unread || !newest}
            onClick={() => newest && read(newest.last)}
          >
            Mark all read
          </Button>
        </div>
      </div>
      {!api && <p className="ta-secondary">Connect to the server to see what’s new in it.</p>}
      {error && <Problem message={error} />}
      {inbox.loading && (
        <p role="status" className="ta-secondary">
          Loading…
        </p>
      )}
      {data && data.roots?.length === 0 && (
        <p className="ta-secondary">
          No folders are being followed.{" "}
          <Button size="sm" variant="ghost" onClick={onSettings}>
            Choose folders
          </Button>
        </p>
      )}
      {data && !groups.length && data.roots?.length !== 0 && (
        <EmptyState
          icon={<InboxIcon size={22} />}
          title="Nothing new yet"
          body="Music that later scans add shows up here, newest first."
        />
      )}
      <div className="app-inbox">
        {groups.map((g) => {
          const unread = data && g.last <= data.readThrough ? 0 : g.unread;
          return (
            <Group
              key={g.first}
              group={g}
              unread={unread}
              api={api}
              onRead={() => read(g.last)}
              {...play}
            />
          );
        })}
      </div>
      {next !== null && (
        <div className="app-more">
          <Button variant="ghost" disabled={busy || !api} onClick={more}>
            Show older music
          </Button>
        </div>
      )}
    </>
  );
}

function Group({
  group,
  unread,
  api,
  onRead,
  currentId,
  onPlay,
  onQueue,
}: TrackActions & {
  group: Digest;
  unread: number;
  api: PersonalApi | null;
  onRead: () => void;
}) {
  const id = useId();
  const menu = useItemMenu();
  const marks = useDownloadMarks();
  const favourites = useFavourites();
  const [open, setOpen] = useState(false);
  // Later pages belong to the group as it was: a growing one starts over.
  const key = `${group.first}/${group.last}`;
  const first = useKeyed(open && api ? key : null, () => (api as PersonalApi).inboxTracks(group));
  const [rest, setRest] = useState<{ key: string; tracks: Track[]; next: number | null } | null>(
    null,
  );
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const later = rest?.key === key ? rest : null;
  const tracks = [...(first.data?.tracks ?? []), ...(later?.tracks ?? [])];
  const next = later ? later.next : (first.data?.next ?? null);
  const more = () => {
    if (!api || next === null) return;
    setBusy(true);
    setFailed(null);
    api
      .inboxTracks(group, next)
      .then(
        (page) =>
          setRest({ key, tracks: [...(later?.tracks ?? []), ...page.tracks], next: page.next }),
        (e: unknown) => setFailed(errorText(e)),
      )
      .finally(() => setBusy(false));
  };
  const title = `${dayLabel(group.addedAt)}, ${timeOfDay(group.addedAt)}`;
  return (
    <section className="app-inbox__group" aria-labelledby={`${id}-title`}>
      <div className="app-inbox__head">
        <button
          type="button"
          className="app-inbox__toggle"
          aria-expanded={open}
          aria-controls={`${id}-tracks`}
          onClick={() => setOpen(!open)}
        >
          <ChevronDown size={18} aria-hidden="true" />
          <span className="app-inbox__title">
            <span id={`${id}-title`}>{title}</span>
            <span className="ta-secondary">
              {trackCount(group.trackCount)}
              {unread > 0 && (
                <span className="app-inbox__unread"> · {unread.toLocaleString()} new</span>
              )}
            </span>
          </span>
        </button>
        {unread > 0 && (
          <Button
            size="sm"
            variant="ghost"
            disabled={!api}
            title="Also marks everything older"
            aria-label={`Mark ${title} and older read`}
            onClick={onRead}
          >
            Mark read
          </Button>
        )}
      </div>
      <div id={`${id}-tracks`} hidden={!open}>
        {first.loading && (
          <p role="status" className="ta-secondary">
            Loading tracks…
          </p>
        )}
        {(first.error ?? failed) && <Problem message={first.error ?? failed ?? ""} />}
        {tracks.length > 0 && (
          <TrackList label={`Added ${title}`}>
            {trackRows(
              tracks,
              currentId,
              (i) => onPlay(tracks, i),
              (_, i) => i + 1,
              onQueue,
              false,
              menu,
              marks,
              favourites,
            )}
          </TrackList>
        )}
        {next !== null && (
          <Button variant="ghost" disabled={busy} onClick={more}>
            Show more tracks
          </Button>
        )}
      </div>
    </section>
  );
}

// Settings → Library updates ----------------------------------------------------------

/** Which folders New music follows, and notifications, for one library. */
export function LibraryUpdatesSection({ scope, title }: { scope: PlaylistScope; title: string }) {
  const tools = usePersonal();
  const api = tools?.api(scope) ?? null;
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const [alertsFailed, setAlertsFailed] = useState<string | null>(null);
  const inbox = useKeyed(
    api ? `inbox/${scope}` : null,
    () => (api as PersonalApi).inbox(),
    tools?.version,
  );
  const alerts = useKeyed(api ? `alerts/${scope}` : null, () => (api as PersonalApi).alerts());
  const { data } = inbox;
  const all = data?.roots === null;
  const followed = new Set(data?.roots ?? data?.sources.map((s) => s.id));
  const follow = (roots: number[] | null) => {
    if (!api || !data) return;
    inbox.set({ ...data, roots });
    setBusy(true);
    setFailed(null);
    api
      .setSources(roots)
      .catch((e: unknown) => setFailed(errorText(e)))
      .finally(() => {
        setBusy(false);
        tools?.changed();
      });
  };
  const notify = (on: boolean) => {
    if (!api) return;
    setBusy(true);
    setAlertsFailed(null);
    api
      .alerts(on)
      .then(alerts.set, (e: unknown) => {
        setAlertsFailed(errorText(e));
        alerts.reload();
      })
      .finally(() => setBusy(false));
  };
  return (
    <Glass as="section" className="app-playback-settings">
      <h2 className="ta-title">{title}</h2>
      {!api && <p className="ta-secondary">{NEEDS_SERVER}</p>}
      {(inbox.error ?? failed) && <Problem message={failed ?? inbox.error ?? ""} />}
      {data && !data.sources.length && (
        <p className="ta-secondary">There are no music folders in this library yet.</p>
      )}
      {data && data.sources.length > 0 && (
        <div role="group" aria-label={`Folders to follow, ${title}`} className="app-updates">
          <p className="ta-secondary">New music shows what scans add to these folders.</p>
          <Checkbox
            label="All folders"
            hint="Includes folders you add later."
            checked={all}
            disabled={busy}
            onChange={(e) => follow(e.target.checked ? null : data.sources.map((s) => s.id))}
          />
          {data.sources.map((s) => (
            <Checkbox
              key={s.id}
              className="app-updates__folder"
              label={s.name}
              checked={all || followed.has(s.id)}
              disabled={busy || all}
              onChange={(e) =>
                follow(
                  data.sources
                    .map((x) => x.id)
                    .filter((id) => (id === s.id ? e.target.checked : followed.has(id))),
                )
              }
            />
          ))}
        </div>
      )}
      {api && (
        <Checkbox
          label="Notify me about new music"
          hint="One notification after a scan settles, on this device only. Tonearm checks once a minute while it’s running."
          checked={alerts.data ?? false}
          disabled={busy || alerts.loading}
          onChange={(e) => notify(e.target.checked)}
        />
      )}
      {(alertsFailed ?? alerts.error) && (
        <Problem
          message={
            alertsFailed
              ? `Notifications are still off: ${alertsFailed}`
              : `Couldn't read the notification setting: ${alerts.error}`
          }
        />
      )}
    </Glass>
  );
}
