import { useCallback, useEffect, useRef, useState } from "react";
import {
  Button,
  Glass,
  PairBrowserDialog,
  PlayerLevel,
  SendspinApprovals,
  SendspinPlayers,
  useSendspinDirectory,
  useSettledDraft,
  type SendspinApi,
  type SendspinGroup,
} from "@tonearm/design";
import { ApiError, api } from "../api";

/** A server without Sendspin answers 404 for the whole directory. */
const directoryApi: SendspinApi = {
  list: () =>
    api.sendspin.list().catch((e: unknown) => {
      if (e instanceof ApiError && e.status === 404)
        throw new Error("Update the server to use synchronized players.");
      throw e;
    }),
  code: api.sendspin.code,
  change: api.sendspin.change,
};

/** Sendspin speakers and paired browsers on the signed-in account. */
export function SendspinSection() {
  const { data, error, change } = useSendspinDirectory(directoryApi);
  const [pairing, setPairing] = useState(false);
  return (
    <Glass as="section" className="admin-panel" aria-labelledby="sendspin-title">
      <div className="admin-cast-row">
        <div>
          <h2 id="sendspin-title" className="ta-title">
            Sendspin and browsers
          </h2>
          <p className="ta-secondary">
            Players on your account that play in sync. Each group is one player in Tonearm Connect.
          </p>
        </div>
        <Button disabled={!data} onClick={() => setPairing(true)}>
          Pair browser
        </Button>
      </div>
      {error && <p className="admin-error">{error}</p>}
      {!data && !error && <p className="ta-secondary">Loading…</p>}
      {data && (
        <>
          <SendspinApprovals directory={data} change={change} />
          <SendspinPlayers
            directory={data}
            change={change}
            groupControls={(group) => <GroupVolume key={group.id} group={group} />}
          />
        </>
      )}
      <PairBrowserDialog
        api={directoryApi}
        open={pairing}
        onClose={() => setPairing(false)}
        server={location.origin}
        players={data?.players}
      />
    </Glass>
  );
}

type Session = Awaited<ReturnType<typeof api.sendspin.group>>;

/** The group's own fader, on top of each player's level. */
function GroupVolume({ group }: { group: SendspinGroup }) {
  const { id, name } = group;
  const [session, setSession] = useState<Session | null>(null);
  const load = useCallback(
    () =>
      api.sendspin.group(id).then(setSession, () => {
        // It went offline; the directory says so on its next refresh.
        setSession(null);
      }),
    [id],
  );
  useEffect(() => {
    const first = setTimeout(() => void load(), 0);
    const timer = setInterval(() => {
      if (!document.hidden) void load();
    }, 4000);
    return () => {
      clearTimeout(first);
      clearInterval(timer);
    };
  }, [load]);
  if (!session) return null;
  return <GroupFader id={id} name={name} session={session} load={load} />;
}

function GroupFader({
  id,
  name,
  session,
  load,
}: {
  id: string;
  name: string;
  session: Session;
  load: () => Promise<void>;
}) {
  const { sessionId, volume, muted } = session;
  // What the server has, so only what changed is sent.
  const known = useRef({ volume, muted });
  useEffect(() => {
    known.current = { volume, muted };
  }, [session, volume, muted]);
  const { value, change, error } = useSettledDraft({ volume, muted }, async (next) => {
    try {
      if (next.volume !== known.current.volume)
        await api.sendspin.control(id, sessionId, { type: "volume", level: next.volume });
      if (next.muted !== known.current.muted)
        await api.sendspin.control(id, sessionId, { type: "mute", muted: next.muted });
      known.current = next;
    } catch (e) {
      // A new session replaced this one, or the group went away. The reading below catches up.
      if (!(e instanceof ApiError && (e.status === 409 || e.status === 404))) throw e;
    } finally {
      await load();
    }
  });
  return (
    <div>
      <PlayerLevel
        caption="Group volume"
        label={`Group volume of ${name}`}
        name={`group ${name}`}
        level={value.volume}
        muted={value.muted}
        onLevel={(level) => change({ volume: level })}
        onMuted={(m) => change({ muted: m })}
      />
      {error && (
        <p className="admin-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
