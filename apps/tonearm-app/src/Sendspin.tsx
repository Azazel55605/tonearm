/** Synchronized players: this device as a receiver, and managing groups, speakers and browsers. */
import { useEffect, useState } from "react";
import {
  Button,
  Checkbox,
  Dialog,
  Glass,
  PairBrowserDialog,
  SendspinApprovals,
  SendspinGroupPanel,
  SendspinPlayers,
  TextField,
  sendspinGroups,
  useSendspinDirectory,
} from "@tonearm/design";
import { errorText } from "./bridge";
import { connect } from "./connectBridge";
import { Problem } from "./screens";
import { sendspin, type ReceiverStatus } from "./sendspinBridge";

/** Tonearm Connect: the saved speakers and browsers, and pairing a new browser. */
export function ManagePlayers({
  serverUrl,
  narrow,
  onOpen,
}: {
  serverUrl: string;
  narrow: boolean;
  /** Opens a group's player screen. */
  onOpen: (groupId: string) => void;
}) {
  const [managing, setManaging] = useState(false);
  const [pairing, setPairing] = useState(false);
  const { data, error, change } = useSendspinDirectory(sendspin, managing || pairing);
  return (
    <section className="app-connect-group" aria-labelledby="sync-players-title">
      <h2 id="sync-players-title" className="ta-title">
        Speakers and browsers
      </h2>
      <p className="ta-secondary">
        Play in sync on Sendspin speakers, browsers and other Tonearm devices.
      </p>
      <div className="app-receiver-actions">
        <Button onClick={() => setManaging(true)}>Manage players</Button>
        <Button variant="ghost" onClick={() => setPairing(true)}>
          Pair browser
        </Button>
      </div>
      <Dialog
        open={managing}
        onClose={() => setManaging(false)}
        title="Speakers and browsers"
        variant="sheet"
      >
        {managing && (
          <div className="app-sync-players">
            {error && <Problem message={error} />}
            {!data && !error && <p className="ta-secondary">Loading…</p>}
            {data && (
              <>
                <SendspinApprovals directory={data} change={change} />
                <SendspinPlayers
                  directory={data}
                  change={change}
                  groupControls={(g) => (
                    <div>
                      <Button
                        size="sm"
                        aria-label={`Open ${g.name}`}
                        onClick={() => {
                          setManaging(false);
                          onOpen(g.id);
                        }}
                      >
                        Open player
                      </Button>
                    </div>
                  )}
                />
              </>
            )}
          </div>
        )}
      </Dialog>
      <PairBrowserDialog
        api={sendspin}
        open={pairing}
        onClose={() => setPairing(false)}
        server={serverUrl}
        players={data?.players}
        variant={narrow ? "sheet" : "dialog"}
      />
    </section>
  );
}

/** A group's player screen: its members, with their own levels and timing. */
export function GroupMembers({ groupId }: { groupId: string }) {
  const { data, error, change } = useSendspinDirectory(sendspin);
  const groups = data ? sendspinGroups(data.players) : [];
  const group = groups.find((g) => g.id === groupId);
  return (
    <section className="app-connect-group" aria-labelledby="group-players-title">
      <h2 id="group-players-title" className="ta-title">
        Players
      </h2>
      {error && <Problem message={error} />}
      {group && <SendspinGroupPanel group={group} groups={groups} change={change} hideTitle />}
    </section>
  );
}

/** This device's receiver status, kept up to date by the app. */
export function useSyncReceiver() {
  const [status, setStatus] = useState<ReceiverStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let live = true;
    let updated = false;
    const listener = sendspin.onChange((s) => {
      updated = true;
      if (live) setStatus(s);
    });
    sendspin.receiver().then(
      // An event that arrived first is newer.
      (s) => live && !updated && setStatus(s),
      () => undefined,
    );
    return () => {
      live = false;
      void listener.then(
        (off) => off(),
        () => undefined,
      );
    };
  }, []);
  const configure = (enabled: boolean, name: string) => {
    setBusy(true);
    setError(null);
    sendspin
      .configure(enabled, name)
      .then(setStatus, (e: unknown) => setError(errorText(e)))
      .finally(() => setBusy(false));
  };
  return { status, error, busy, configure };
}

/** What the receiver is doing, in one line. */
export function receiverText(s: ReceiverStatus): string {
  if (!s.connected) return s.error ? "Not connected" : "Connecting…";
  const group = s.group ?? "a group";
  if (!s.playing) return `Ready in ${group}`;
  const track = [s.title, s.artist].filter(Boolean).join(" · ");
  return track ? `Playing ${track} in ${group}` : `Playing in ${group}`;
}

/** Longest name the receiver takes. */
export const RECEIVER_NAME = 48;

/** The name to offer first: the last one used, or this device's Connect name. */
export function useReceiverName(status: ReceiverStatus | null) {
  const [fallback, setFallback] = useState("");
  useEffect(() => {
    let live = true;
    connect.settings().then(
      (p) => live && p && setFallback(p.name),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, []);
  return [...(status?.name || fallback)].slice(0, RECEIVER_NAME).join("");
}

/** Output → This device: play in sync with other players. */
export function SyncReceiver() {
  const { status, error, busy, configure } = useSyncReceiver();
  const suggested = useReceiverName(status);
  const [draft, setDraft] = useState<string | null>(null);
  if (!status) return null;
  const name = draft ?? suggested;
  return (
    <Glass
      as="section"
      className="app-playback-settings app-sync-receiver"
      aria-labelledby="sync-receiver-title"
    >
      <h2 id="sync-receiver-title" className="ta-title">
        Synchronized audio
      </h2>
      {!status.enabled && (
        <TextField
          label="Player name"
          hint="Used the first time this device joins. Rename it later under Tonearm Connect, Manage players."
          maxLength={RECEIVER_NAME}
          value={name}
          disabled={busy}
          onChange={(e) => setDraft(e.target.value)}
        />
      )}
      <Checkbox
        label="Receive synchronized audio"
        hint="Plays in time with speakers, browsers and other devices on your account. Turning it on stops playback here, and playing music here turns it off."
        checked={status.enabled}
        disabled={busy || (!status.enabled && !name.trim())}
        onChange={(e) => configure(e.target.checked, name.trim())}
      />
      {status.enabled && (
        <>
          <p role="status">{receiverText(status)}</p>
          <p className="ta-tertiary">
            {[
              status.name,
              status.output && `Output: ${status.output}`,
              status.connected && `Volume ${status.volume}%`,
            ]
              .filter(Boolean)
              .join(" · ")}
          </p>
        </>
      )}
      {(error ?? status.error) && <Problem message={error ?? status.error ?? ""} />}
    </Glass>
  );
}
