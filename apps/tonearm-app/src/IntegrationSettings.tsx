/** Settings → Integrations: ListenBrainz for the signed-in account, Discord for this desktop. */
import { useRef, useState } from "react";
import { ExternalLink } from "lucide-react";
import {
  Button,
  Checkbox,
  Dialog,
  Glass,
  TextField,
  type IntegrationStatus,
  type ListenBrainzStatus,
} from "@tonearm/design";
import { integrations, type DiscordPresence } from "./integrations";
import { DISCORD_URL, LISTENBRAINZ_URL, useOpenLink } from "./links";
import { ago, timeOfDay } from "./listening";
import { history } from "./bridge";
import { PodcastsOffSection } from "./Podcasts";
import { SecretForm } from "./SecretForm";
import { useOnScreen, useSnapshot, type Snapshot } from "./useSnapshot";

const plays = (n: number) => (n === 1 ? "1 play" : `${n} plays`);

function Problem({ children }: { children: string | null }) {
  return children ? (
    <p className="app-error" role="alert">
      {children}
    </p>
  ) : null;
}

type Linked = Extract<ListenBrainzStatus, { linked: true }>;

/** What went wrong while sending, and what happens next. */
function sendingProblem(lb: Linked) {
  if (lb.error === "relink")
    return "ListenBrainz no longer accepts your token. Replace it to share again.";
  if (lb.error === "skipped")
    return "ListenBrainz didn’t accept one of your plays, so it was skipped. Later plays are still sent.";
  if (lb.error === "retry")
    return `ListenBrainz couldn’t be reached.${
      lb.retryAt && lb.retryAt > Date.now()
        ? ` Tonearm tries again at ${timeOfDay(lb.retryAt)}.`
        : ""
    }`;
  return null;
}

function ListenBrainzSection({
  state,
  active,
}: {
  state: Snapshot<IntegrationStatus>;
  active: boolean;
}) {
  const openLink = useOpenLink();
  const device = useSnapshot(integrations.deviceListens, { active, everyMs: 15_000 });
  const paused = useSnapshot(async () => (await history.get())?.paused ?? false, { active });
  const [dialog, setDialog] = useState<"replace" | "unlink" | null>(null);
  const lb = state.data?.listenBrainz;
  if (!lb) return null;
  const deviceOn =
    lb.generation !== null && !!device.data && device.data.generation === lb.generation;
  // Start both requests on the current account. A slow local save must never
  // delay an unlink until after the user has switched accounts.
  const withdraw = (change: () => Promise<IntegrationStatus>) => {
    if (device.data?.generation) void device.run(() => integrations.setDeviceListens(null));
    return state.run(change);
  };
  const link = (token: string) => {
    setDialog(null);
    // A new token starts with sharing off, so this device's own switch goes off too. A token that
    // isn't accepted changes nothing.
    void state
      .run(() => integrations.listenBrainzLink(token))
      .then((ok) => ok && device.run(() => integrations.setDeviceListens(null)));
  };
  const tokenForm = (submit: string) => (
    <>
      <Button
        icon={<ExternalLink size={16} />}
        onClick={() => openLink(LISTENBRAINZ_URL)}
        title={LISTENBRAINZ_URL}
      >
        Open ListenBrainz settings
      </Button>
      <SecretForm
        label="User token"
        hint="Copy it from your ListenBrainz settings. It’s kept on your Tonearm server."
        submit={submit}
        busy={state.busy}
        onSubmit={link}
      />
    </>
  );
  const problem = lb.linked ? sendingProblem(lb) : null;
  return (
    <Glass as="section" className="app-playback-settings" aria-labelledby="listenbrainz-title">
      <h2 id="listenbrainz-title" className="ta-title">
        ListenBrainz
      </h2>
      {!lb.linked ? (
        <div className="app-integration">
          <p className="ta-secondary">
            Link your account to get recommendations from your own library in Discover. Linking
            doesn’t share anything you play.
          </p>
          {tokenForm("Link account")}
        </div>
      ) : (
        <>
          <div className="app-integration">
            <p>
              Linked as <strong>{lb.username}</strong>
            </p>
            <div className="app-integration__actions">
              <Button size="sm" disabled={state.busy} onClick={() => setDialog("replace")}>
                Replace token
              </Button>
              <Button
                size="sm"
                variant="ghost"
                disabled={state.busy}
                onClick={() => setDialog("unlink")}
              >
                Unlink
              </Button>
            </div>
          </div>
          <Checkbox
            label="Share server music with ListenBrainz"
            hint="Sends the artist, title, album, time played, MusicBrainz ID if known and your Tonearm version, for music you play from now on, including downloads. Skips, ambient sound, streaming services and podcasts are never sent."
            checked={lb.sharing}
            disabled={state.busy}
            onChange={(e) =>
              e.target.checked
                ? void state.run(() => integrations.listenBrainzSharing(true))
                : void withdraw(() => integrations.listenBrainzSharing(false))
            }
          />
          {lb.sharing && lb.generation !== null && device.data && (
            <Checkbox
              label="Also share music on this device"
              hint="Applies to this device only. Plays wait here until your server can be reached."
              checked={deviceOn}
              disabled={device.busy || state.busy}
              onChange={(e) => {
                const generation = e.target.checked ? lb.generation : null;
                void device.run(() => integrations.setDeviceListens(generation));
              }}
            />
          )}
          {lb.sharing && (
            <dl className="app-integration__facts">
              <div>
                <dt>Waiting on the server</dt>
                <dd>{plays(lb.pending)}</dd>
              </div>
              {deviceOn && (
                <div>
                  <dt>Waiting on this device</dt>
                  <dd>{plays(device.data?.pending ?? 0)}</dd>
                </div>
              )}
              <div>
                <dt>Last sent</dt>
                <dd>{lb.lastSent ? ago(lb.lastSent) : "Nothing sent yet"}</dd>
              </div>
              {paused.data !== null && (
                <div>
                  <dt>Pause history on this device</dt>
                  <dd>{paused.data ? "On, so new plays here aren’t counted or shared" : "Off"}</dd>
                </div>
              )}
            </dl>
          )}
          {problem && <p className="app-integration__problem">{problem}</p>}
          {lb.sharing && lb.error !== "relink" && (lb.pending > 0 || lb.error === "retry") && (
            <Button
              size="sm"
              className="app-integration__retry"
              disabled={state.busy}
              onClick={() => void state.run(integrations.listenBrainzRetry)}
            >
              Send now
            </Button>
          )}
        </>
      )}
      <Problem>{state.error ?? device.error}</Problem>
      <Dialog
        open={dialog === "replace"}
        onClose={() => setDialog(null)}
        title="Replace your ListenBrainz token"
        actions={<Button onClick={() => setDialog(null)}>Cancel</Button>}
      >
        <div className="app-integration">
          <p className="ta-secondary">
            This turns sharing off and drops plays that are still waiting. Turn sharing on again
            afterwards.
          </p>
          {dialog === "replace" && tokenForm("Replace token")}
        </div>
      </Dialog>
      <Dialog
        open={dialog === "unlink"}
        onClose={() => setDialog(null)}
        title="Unlink ListenBrainz?"
        actions={
          <>
            <Button onClick={() => setDialog(null)}>Cancel</Button>
            <Button
              variant="primary"
              onClick={() => {
                setDialog(null);
                void withdraw(integrations.listenBrainzUnlink);
              }}
            >
              Unlink
            </Button>
          </>
        }
      >
        <p className="ta-secondary">
          Your server forgets the token and drops plays that are still waiting, on every device.
          Plays already sent stay on ListenBrainz.
        </p>
      </Dialog>
    </Glass>
  );
}

const discordText: Record<DiscordPresence["status"], string> = {
  disabled: "Off",
  waiting: "Looking for Discord…",
  connecting: "Connecting to Discord…",
  connected: "Connected. Your music shows when something plays.",
  active: "Showing what you’re playing",
  unavailable: "Discord isn’t open on this computer. Tonearm keeps looking for it.",
  rejected: "Discord didn’t accept this application ID. Check the number.",
};
const validId = (id: string) => /^\d{15,20}$/.test(id);

/** Works without a server. Only shown where the desktop app offers it. */
function DiscordSection({ active }: { active: boolean }) {
  const openLink = useOpenLink();
  const state = useSnapshot(integrations.discord, { active, everyMs: 3000 });
  const [draft, setDraft] = useState<string | null>(null);
  const d = state.data;
  if (!d) return null;
  // Kept as text: these numbers are too long for JavaScript.
  const id = draft ?? d.applicationId;
  const save = (enabled: boolean, applicationId: string) =>
    void state
      .run(() => integrations.setDiscord(enabled, applicationId))
      .then((ok) => ok && setDraft(null));
  return (
    <Glass as="section" className="app-playback-settings" aria-labelledby="discord-title">
      <h2 id="discord-title" className="ta-title">
        Discord
      </h2>
      <Checkbox
        label="Show what I’m playing on Discord"
        hint="Shows the title, artist and time of your own music playing on this computer, through the Discord app here. It clears when you pause, stop or pause your history. Streaming services, podcasts, ambient sound and other rooms never show."
        checked={d.enabled}
        disabled={state.busy || (!d.enabled && !validId(id))}
        // Turning it off keeps the saved ID, not a half-typed one.
        onChange={(e) => save(e.target.checked, e.target.checked ? id : d.applicationId)}
      />
      <form
        className="app-secret-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (validId(id)) save(d.enabled, id);
        }}
      >
        <TextField
          label="Discord application ID"
          hint="A long number from an application you make in Discord’s developer portal. Its name shows on your profile."
          inputMode="numeric"
          autoComplete="off"
          maxLength={20}
          value={id}
          disabled={state.busy}
          onChange={(e) => setDraft(e.target.value.replace(/\D/g, ""))}
        />
        {draft !== null && draft !== d.applicationId && (
          <Button type="submit" disabled={state.busy || !validId(id)}>
            Save ID
          </Button>
        )}
      </form>
      <Button
        size="sm"
        variant="ghost"
        className="app-integration__retry"
        icon={<ExternalLink size={16} />}
        title={DISCORD_URL}
        onClick={() => openLink(DISCORD_URL)}
      >
        Open Discord’s developer portal
      </Button>
      {d.enabled && (
        <p role="status" className="ta-secondary">
          {discordText[d.status]}
        </p>
      )}
      <Problem>{state.error}</Problem>
    </Glass>
  );
}

/** Personal links of the signed-in account. Give it the account as its key. */
function AccountIntegrations({ active }: { active: boolean }) {
  const state = useSnapshot(integrations.status, { active, everyMs: 15_000 });
  if (state.missing)
    return (
      <p className="ta-secondary">Update your Tonearm server to link ListenBrainz and podcasts.</p>
    );
  if (!state.data)
    return state.problem ? (
      <div className="app-podcast-problem">
        <Problem>{state.problem}</Problem>
        <Button size="sm" onClick={state.reload}>
          Try again
        </Button>
      </div>
    ) : (
      <p className="ta-secondary">Loading…</p>
    );
  return (
    <>
      <ListenBrainzSection state={state} active={active} />
      <PodcastsOffSection state={state} />
    </>
  );
}

/** `account` is null while no server can be reached. */
export function IntegrationSettings({
  account,
  desktop,
}: {
  account: string | null;
  desktop: boolean;
}) {
  const box = useRef<HTMLDivElement>(null);
  const active = useOnScreen(box);
  return (
    <div className="app-stacks" ref={box}>
      <div className="app-stack">
        {account ? (
          <AccountIntegrations key={account} active={active} />
        ) : (
          <p className="ta-secondary">Connect to your server to link ListenBrainz.</p>
        )}
      </div>
      {desktop && (
        <div className="app-stack">
          <DiscordSection active={active} />
        </div>
      )}
    </div>
  );
}
