/** Integrations → Home Assistant: pairings, what each may do, and setting one up. */
import { Link2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { Button, Checkbox, Dialog, EmptyState, Glass, TextField } from "@tonearm/design";
import { api, errorMessage, formatDate } from "../api";
import {
  outputKey,
  type HomePairing,
  type OutputGrant,
  type PairableCard,
  type PairableOutput,
} from "../integrations";

const OUTPUTS_MAX = 32;
const SCENES_MAX = 64;
const CARDS_MAX = 32;
const NAME_MAX = 100;

type Grants = Record<string, OutputGrant>;
interface Choices {
  outputs: PairableOutput[];
  cards: PairableCard[];
}

const loadChoices = async (): Promise<Choices> => {
  const [outputs, cards] = await Promise.all([
    api.integrations.outputs(),
    api.integrations.cards(),
  ]);
  // Scenes have buttons of their own.
  return { outputs, cards: cards.filter((c) => c.selection && c.selection.type !== "scene") };
};

const count = (n: number, one: string, many: string) =>
  `${n.toLocaleString()} ${n === 1 ? one : many}`;

/** What a pairing may do on one output, in words. */
export function grantText(g: OutputGrant): string {
  const extra = [
    g.transport && "control playback",
    g.metadata && "see track details",
    g.volume && "change volume",
    g.scenes?.length && `run ${count(g.scenes.length, "scene", "scenes")}`,
    g.cards?.length && `play ${count(g.cards.length, "music card", "music cards")}`,
  ].filter(Boolean);
  return extra.length ? `Can ${extra.join(", ")}` : "Can only see whether it's playing";
}

/** Drops whatever is gone or changed, so nothing outdated is approved again. */
export function pruneGrants(grants: Grants, { outputs, cards }: Choices): Grants {
  const next: Grants = {};
  for (const o of outputs) {
    const key = outputKey(o.output);
    const g = grants[key];
    if (!g || !o.available) continue;
    next[key] = {
      ...g,
      volume: !!g.volume && o.volume,
      scenes: (g.scenes ?? []).filter((id) => o.scenes.some((s) => s.id === id)),
      cards: (g.cards ?? []).filter((c) =>
        cards.some((x) => x.id === c.id && x.revision === c.revision),
      ),
    };
  }
  return next;
}

function CopyValue({ label, value, button }: { label: string; value: string; button: string }) {
  const [said, setSaid] = useState<string | null>(null);
  return (
    <div className="admin-stack">
      <span className="ta-label">{label}</span>
      <pre className="admin-command ta-data" tabIndex={0} aria-label={label}>
        {value}
      </pre>
      <div className="admin-row admin-row--start">
        <Button
          size="sm"
          onClick={() =>
            void (async () => {
              try {
                await navigator.clipboard.writeText(value);
                setSaid("Copied.");
              } catch {
                // Browsers only allow copying on HTTPS and localhost.
                setSaid("Your browser didn't allow copying. Select the text and copy it.");
              }
            })()
          }
        >
          {button}
        </Button>
        {said && <span role="status">{said}</span>}
      </div>
    </div>
  );
}

function InstallSteps() {
  return (
    <ol className="admin-steps">
      <li>
        Copy <code className="ta-data">custom_components/tonearm</code> from{" "}
        <code className="ta-data">integrations/home-assistant</code> in the Tonearm repository into
        your Home Assistant configuration folder, then restart Home Assistant. It needs version
        2026.12 or later.
      </li>
      <li>
        In Home Assistant, open Settings, then Devices &amp; services, choose Add integration and
        select Tonearm.
      </li>
      <li>Enter the server address and the key.</li>
    </ol>
  );
}

/** One output: whether it's included, and everything beyond seeing its state. */
function OutputGrantFields({
  output: o,
  cards,
  grant,
  full,
  onChange,
}: {
  output: PairableOutput;
  cards: PairableCard[];
  grant: OutputGrant | undefined;
  /** No more outputs fit. */
  full: boolean;
  onChange: (grant: OutputGrant | undefined) => void;
}) {
  const scenes = grant?.scenes ?? [];
  const chosen = grant?.cards ?? [];
  return (
    <li className="admin-grant">
      <Checkbox
        label={o.name}
        hint={o.available ? undefined : "Not available now. Turn it on to pair it."}
        checked={!!grant}
        disabled={!grant && (!o.available || full)}
        onChange={(e) => onChange(e.target.checked ? { output: o.output } : undefined)}
      />
      {grant && (
        <div className="admin-grant__options" role="group" aria-label={`Allowed on ${o.name}`}>
          <p className="ta-secondary">
            Home Assistant sees whether it&apos;s playing. Allow more if you want:
          </p>
          <Checkbox
            label="Control playback"
            hint="Play, pause, stop, skip, seek, shuffle and repeat."
            checked={!!grant.transport}
            onChange={(e) => onChange({ ...grant, transport: e.target.checked })}
          />
          <Checkbox
            label="See track details"
            hint="Title, artist, album and position."
            checked={!!grant.metadata}
            onChange={(e) => onChange({ ...grant, metadata: e.target.checked })}
          />
          {o.volume && (
            <Checkbox
              label="Change volume"
              checked={!!grant.volume}
              onChange={(e) => onChange({ ...grant, volume: e.target.checked })}
            />
          )}
          {o.scenes.length > 0 && (
            <fieldset>
              <legend className="ta-label">Scene buttons</legend>
              <p className="ta-secondary">
                A scene can change what plays and how loud, even with the controls above turned off.
              </p>
              {o.scenes.map((s) => (
                <Checkbox
                  key={s.id}
                  label={s.name}
                  checked={scenes.includes(s.id)}
                  disabled={!scenes.includes(s.id) && scenes.length >= SCENES_MAX}
                  onChange={(e) =>
                    onChange({
                      ...grant,
                      scenes: e.target.checked
                        ? [...scenes, s.id]
                        : scenes.filter((id) => id !== s.id),
                    })
                  }
                />
              ))}
            </fieldset>
          )}
          {cards.length > 0 && (
            <fieldset>
              <legend className="ta-label">Music card buttons</legend>
              <p className="ta-secondary">
                A card replaces what&apos;s in the queue. Changing the card later withdraws its
                button.
              </p>
              {cards.map((c) => {
                const on = chosen.some((x) => x.id === c.id);
                return (
                  <Checkbox
                    key={c.id}
                    label={c.label}
                    checked={on}
                    disabled={!on && chosen.length >= CARDS_MAX}
                    onChange={(e) =>
                      onChange({
                        ...grant,
                        cards: e.target.checked
                          ? [...chosen, { id: c.id, revision: c.revision }]
                          : chosen.filter((x) => x.id !== c.id),
                      })
                    }
                  />
                );
              })}
            </fieldset>
          )}
        </div>
      )}
    </li>
  );
}

function PairDialog({ onPaired, onClose }: { onPaired: () => void; onClose: () => void }) {
  const [name, setName] = useState("Home Assistant");
  const [choices, setChoices] = useState<Choices | null>(null);
  const [grants, setGrants] = useState<Grants>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Only ever kept here: closing the dialog forgets it.
  const [token, setToken] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    loadChoices().then(
      (next) => live && setChoices(next),
      (e: unknown) => live && setError(errorMessage(e)),
    );
    return () => {
      live = false;
    };
  }, []);
  const chosen = Object.values(grants);
  const text = name.trim();
  const long = [...text].length > NAME_MAX;

  const pair = async () => {
    setBusy(true);
    setError(null);
    try {
      const made = await api.integrations.pair({
        type: "homeAssistant",
        name: text,
        outputs: chosen,
      });
      setToken(made.token);
      onPaired();
    } catch (e) {
      const why = errorMessage(e);
      // An output or card may have changed: show what's there now, and let it be checked again.
      const next = await loadChoices().catch(() => null);
      if (next) {
        const kept = pruneGrants(grants, next);
        setChoices(next);
        setGrants(kept);
      }
      setError(why);
    } finally {
      setBusy(false);
    }
  };

  if (token)
    return (
      <Dialog
        open
        onClose={onClose}
        title="Connect Home Assistant"
        className="ta-dialog--wide"
        actions={
          <Button variant="primary" onClick={onClose}>
            Done
          </Button>
        }
      >
        <div className="admin-stack">
          <p>
            Copy the key now. It&apos;s shown only once, and anyone who has it can do what you just
            allowed.
          </p>
          <CopyValue label="Server address" value={location.origin} button="Copy address" />
          <CopyValue label="Key" value={token} button="Copy key" />
          <InstallSteps />
          <p className="ta-secondary">
            If Home Assistant can&apos;t reach that address, use one that works from its computer.
          </p>
        </div>
      </Dialog>
    );
  return (
    <Dialog
      open
      onClose={onClose}
      title="Pair Home Assistant"
      className="ta-dialog--wide"
      actions={
        <>
          <Button disabled={busy} onClick={onClose}>
            Cancel
          </Button>
          <Button
            variant="primary"
            disabled={busy || !text || long || !chosen.length}
            onClick={() => void pair()}
          >
            {busy ? "Pairing…" : "Pair"}
          </Button>
        </>
      }
    >
      <div className="admin-stack">
        <TextField
          label="Name"
          value={name}
          error={long ? `Use up to ${NAME_MAX} characters.` : null}
          onChange={(e) => setName(e.target.value)}
        />
        {!choices && !error && <p role="status">Looking for players…</p>}
        {choices && (
          <fieldset className="admin-grants" disabled={busy}>
            <legend className="ta-label">Players</legend>
            {choices.outputs.length === 0 && (
              <p className="ta-secondary">
                No players yet. Add a receiver, or open Tonearm on a device in the room.
              </p>
            )}
            <ul role="list">
              {choices.outputs.map((o) => {
                const key = outputKey(o.output);
                return (
                  <OutputGrantFields
                    key={key}
                    output={o}
                    cards={choices.cards}
                    grant={grants[key]}
                    full={chosen.length >= OUTPUTS_MAX}
                    onChange={(g) =>
                      setGrants((all) =>
                        g
                          ? { ...all, [key]: g }
                          : Object.fromEntries(Object.entries(all).filter(([k]) => k !== key)),
                      )
                    }
                  />
                );
              })}
            </ul>
          </fieldset>
        )}
        {error && (
          <p className="admin-error" role="alert">
            {error}
          </p>
        )}
      </div>
    </Dialog>
  );
}

export function HomeAssistant() {
  const [pairings, setPairings] = useState<HomePairing[] | null>(null);
  const [names, setNames] = useState<Record<string, string>>({});
  const [error, setError] = useState<string | null>(null);
  const [pairing, setPairing] = useState(false);
  const [removing, setRemoving] = useState<HomePairing | null>(null);
  const [busy, setBusy] = useState(false);
  const load = useCallback(
    () =>
      api.integrations.pairings().then(
        (list) => {
          setPairings(list);
          setError(null);
        },
        (e: unknown) => setError(errorMessage(e)),
      ),
    [],
  );
  useEffect(() => {
    let live = true;
    const first = setTimeout(() => void load(), 0);
    // Only for the players' names.
    api.integrations.outputs().then(
      (list) =>
        live && setNames(Object.fromEntries(list.map((o) => [outputKey(o.output), o.name]))),
      () => undefined,
    );
    return () => {
      live = false;
      clearTimeout(first);
    };
  }, [load]);
  const revoke = async (p: HomePairing) => {
    setBusy(true);
    try {
      await api.integrations.unpair(p.id);
      await load();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
      setRemoving(null);
    }
  };
  return (
    <div className="admin-columns">
      <Glass as="section" className="admin-panel" aria-labelledby="home-title">
        <div className="admin-row">
          <h2 id="home-title" className="ta-title">
            Home Assistant
          </h2>
          <Button onClick={() => setPairing(true)}>Pair Home Assistant</Button>
        </div>
        <p className="ta-secondary">
          Your players become media players in Home Assistant, with buttons for the scenes and music
          cards you allow. Each pairing only reaches the players you choose.
        </p>
        {error && (
          <p className="admin-error" role="alert">
            {error}
          </p>
        )}
        {!pairings && !error && <p role="status">Loading…</p>}
        {pairings?.length === 0 && (
          <EmptyState
            icon={<Link2 size={22} />}
            title="Not paired yet"
            body="Pair Home Assistant to use your players in dashboards and automations."
          />
        )}
        {!!pairings?.length && (
          <ul className="admin-changes" role="list" aria-label="Home Assistant pairings">
            {pairings.map((p) => (
              <li key={p.id}>
                <div className="admin-row">
                  <span>
                    <strong>{p.policy.name}</strong>
                    <br />
                    <span className="ta-secondary">Paired {formatDate(p.createdAt / 1000)}</span>
                  </span>
                  <Button
                    size="sm"
                    variant="ghost"
                    aria-label={`Revoke ${p.policy.name}`}
                    onClick={() => setRemoving(p)}
                  >
                    Revoke…
                  </Button>
                </div>
                <dl className="admin-grant-list">
                  {p.policy.outputs.map((g) => {
                    const key = outputKey(g.output);
                    return (
                      <div key={key}>
                        <dt>{names[key] ?? "A player that isn't listed now"}</dt>
                        <dd className="ta-secondary">{grantText(g)}</dd>
                      </div>
                    );
                  })}
                </dl>
              </li>
            ))}
          </ul>
        )}
        {!!pairings?.length && (
          <p className="admin-note">
            To change what one may do, pair again, enter the new key under Reconfigure in Home
            Assistant, then revoke the old pairing.
          </p>
        )}
      </Glass>
      <Glass as="section" className="admin-panel" aria-labelledby="home-install">
        <h2 id="home-install" className="ta-title">
          Set it up
        </h2>
        <InstallSteps />
        <p className="ta-secondary">
          Pair first to get the key. Home Assistant asks the server for changes every few seconds,
          and the music keeps coming from Tonearm.
        </p>
      </Glass>
      {pairing && <PairDialog onPaired={() => void load()} onClose={() => setPairing(false)} />}
      <Dialog
        open={removing !== null}
        onClose={() => setRemoving(null)}
        title={removing ? `Revoke ${removing.policy.name}?` : "Revoke pairing?"}
        actions={
          <>
            <Button onClick={() => setRemoving(null)}>Keep pairing</Button>
            <Button
              variant="primary"
              disabled={busy}
              onClick={() => removing && void revoke(removing)}
            >
              Revoke pairing
            </Button>
          </>
        }
      >
        <p>
          Home Assistant loses access at once, and its automations for these players stop working.
          Pair again to give it a new key.
        </p>
      </Dialog>
    </div>
  );
}
