import { useEffect, useId, useRef, useState, type InputHTMLAttributes } from "react";
import { LampFloor, Radar } from "lucide-react";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { SelectField, TextField, type SelectOption } from "./Form";
import { Segmented } from "./Segmented";
import { Slider } from "./Slider";

const modes = [
  { value: "off", label: "Off" },
  { value: "ambient", label: "Ambient" },
  { value: "reactive", label: "Reactive" },
] as const;
type Mode = (typeof modes)[number]["value"];

export interface GoveeLight {
  address: string;
  name: string;
  target: string;
  mode: Mode;
  brightness: number;
  smoothing: number;
  delayMs: number;
}

export interface FoundLight {
  address: string;
  model: string;
}

const states = {
  checking: "Checking light…",
  unavailable: "Unavailable",
  syncing: "Following playback",
  restoring: "Restoring light…",
  ambient: "Using ambient colour while audio is unavailable",
};
export interface LightingStatus {
  lights: GoveeLight[];
  error: string | null;
  activity: Record<string, { state: keyof typeof states; error: string | null }>;
}

export interface LightingApi {
  get(): Promise<LightingStatus>;
  save(lights: GoveeLight[]): Promise<LightingStatus>;
  discover(): Promise<FoundLight[]>;
}

interface Props {
  api: LightingApi;
  targets: SelectOption[];
  scope: "server" | "app" | "tv";
  editText?: (
    field: "lightAddress" | "lightName",
    value: string,
    commit: (value: string) => void,
  ) => InputHTMLAttributes<HTMLInputElement>;
}

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

function LightSlider({
  label,
  value,
  min = 0,
  onChange,
  delay = false,
}: {
  label: string;
  value: number;
  min?: number;
  onChange: (value: number) => void;
  delay?: boolean;
}) {
  const text = delay ? `${value} ms` : `${value}%`;
  return (
    <div>
      <div className="ta-lights__row">
        <span>{label}</span>
        <span className="ta-lights__value">{text}</span>
      </div>
      <Slider
        label={label}
        value={value}
        min={min}
        max={delay ? 3000 : 100}
        step={delay ? 25 : 1}
        valueText={text}
        onChange={onChange}
      />
    </div>
  );
}

function LightPanel({ api, targets, scope, editText }: Props) {
  const [status, setStatus] = useState<LightingStatus | null>(null);
  const [found, setFound] = useState<FoundLight[] | null>(null);
  const [address, setAddress] = useState("");
  const [edit, setEdit] = useState<GoveeLight | null>(null);
  const [busy, setBusy] = useState<"scan" | "save" | null>(null);
  const [error, setError] = useState("");
  const [readError, setReadError] = useState("");
  const lights = status?.lights ?? [];
  const monitor = lights.some((l) => l.mode !== "off");
  useEffect(() => {
    if (busy || edit) return;
    let live = true;
    let pending = false;
    const update = () => {
      if (pending) return;
      pending = true;
      void api
        .get()
        .then(
          (data) => {
            if (live) {
              setReadError("");
              setStatus(data);
            }
          },
          (e: unknown) => {
            if (live) setReadError(message(e));
          },
        )
        .finally(() => {
          pending = false;
        });
    };
    update();
    const timer = monitor
      ? window.setInterval(() => {
          if (!document.hidden) update();
        }, 2500)
      : undefined;
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, [api, busy, edit, monitor]);

  const scan = async () => {
    setBusy("scan");
    setFound(null);
    setError("");
    try {
      setFound(await api.discover());
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(null);
    }
  };
  const save = async (entries: GoveeLight[]) => {
    setBusy("save");
    setError("");
    try {
      setStatus(await api.save(entries));
      setEdit(null);
      setAddress("");
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(null);
    }
  };
  const add = (ip: string, name: string) => {
    if (lights.some((l) => l.address === ip)) {
      setError("This light is already listed.");
      return;
    }
    const parts = ip.split(".");
    if (parts.length !== 4 || parts.some((p) => !/^(0|[1-9]\d{0,2})$/.test(p) || Number(p) > 255)) {
      setError("Enter an IPv4 address such as 192.168.1.24.");
      return;
    }
    setError("");
    setEdit({
      address: ip,
      name,
      mode: "ambient",
      brightness: 50,
      smoothing: 65,
      delayMs: 0,
      target: targets[0]?.value ?? "",
    });
  };

  const disabled = busy !== null || !status;
  const saved = lights.find((l) => l.address === edit?.address);
  const existing = saved !== undefined;
  const available = targets.some((t) => t.value === edit?.target);
  const canKeepTarget = existing && (scope !== "server" || edit?.mode === "off");
  const remaining = lights.filter((l) => l.address !== edit?.address);
  const cancel = () => {
    setEdit(null);
    setError("");
  };
  const problem = error && error !== status?.error && <p role="alert">{error}</p>;
  const fields = edit && (
    <>
      <div>
        <strong>{edit.address}</strong>
        <p className="ta-secondary">
          Pause or stop playback to restore the previous colour, brightness and power.
        </p>
      </div>
      <TextField
        label="Light name"
        value={edit.name}
        maxLength={64}
        onChange={(e) => setEdit({ ...edit, name: e.target.value })}
        {...editText?.("lightName", edit.name, (name) => setEdit({ ...edit, name }))}
      />
      <SelectField
        label="Follow playback on"
        options={
          available ? targets : [{ value: edit.target, label: "Output unavailable" }, ...targets]
        }
        value={edit.target}
        onChange={(e) => setEdit({ ...edit, target: e.target.value })}
      />
      <div>
        <Segmented
          label="Lighting mode"
          options={modes}
          value={edit.mode}
          onChange={(mode) => setEdit({ ...edit, mode })}
        />
        <p className="ta-secondary ta-lights__hint">
          {edit.mode === "off"
            ? "Keep this light saved without controlling it."
            : edit.mode === "ambient"
              ? "Match the cover artwork. Music without a cover uses warm amber."
              : "Match the cover and pulse with bass and loudness. Falls back to ambient when audio is unavailable."}
        </p>
      </div>
      {edit.mode !== "off" && (
        <>
          <LightSlider
            label="Brightness"
            min={1}
            value={edit.brightness}
            onChange={(brightness) => setEdit({ ...edit, brightness })}
          />
          {edit.mode === "reactive" && (
            <LightSlider
              label="Smoothing"
              value={edit.smoothing}
              onChange={(smoothing) => setEdit({ ...edit, smoothing })}
            />
          )}
          <LightSlider
            label="Light delay"
            delay
            value={edit.delayMs}
            onChange={(delayMs) => setEdit({ ...edit, delayMs })}
          />
        </>
      )}
    </>
  );
  const saveButton = edit && (
    <Button
      variant="primary"
      disabled={disabled || !edit.name.trim() || (!available && !canKeepTarget)}
      onClick={() => {
        const next = { ...edit, name: edit.name.trim() };
        void save(
          existing ? lights.map((l) => (l.address === edit.address ? next : l)) : [...lights, next],
        );
      }}
    >
      Save light
    </Button>
  );
  const cancelButton = (
    <Button disabled={disabled} onClick={cancel}>
      Cancel
    </Button>
  );
  const removeButton = existing && (
    <Button variant="ghost" disabled={disabled} onClick={() => void save(remaining)}>
      Remove light
    </Button>
  );
  // A remote moves through one page, so the TV edits in place.
  if (edit && scope === "tv")
    return (
      <div className="ta-lights">
        {status?.error && <p role="alert">{status.error}</p>}
        {fields}
        <div className="ta-lights__actions">
          {saveButton}
          {cancelButton}
          {removeButton}
        </div>
        {readError && <p role="alert">{readError}</p>}
        {problem}
      </div>
    );
  return (
    <div className="ta-lights">
      {status?.error && <p role="alert">{status.error}</p>}
      {lights.map((l) => {
        const active = status?.activity[l.address];
        const target = targets.find((t) => t.value === l.target);
        const description = active
          ? (active.error ?? states[active.state])
          : target
            ? null
            : "Output unavailable";
        return (
          <div key={l.address} className="ta-lights__row">
            <div>
              <strong>{l.name}</strong>
              <p className="ta-secondary">
                {l.address} · {modes.find((m) => m.value === l.mode)?.label}
                {target && ` · ${target.label}`}
              </p>
              {description && <p role="status">{description}</p>}
            </div>
            <Button
              size="sm"
              aria-label={`Edit ${l.name}`}
              disabled={disabled}
              onClick={() => {
                setError("");
                setEdit(l);
              }}
            >
              Edit
            </Button>
          </div>
        );
      })}
      {targets.length === 0 ? (
        <p className="ta-secondary">Save a receiver first to assign a light.</p>
      ) : (
        <>
          <p className="ta-secondary">
            Enable LAN Control in Govee Home. Assign each light to just one app or server.
          </p>
          <div className="ta-lights__actions">
            <Button disabled={disabled} icon={<Radar size={18} />} onClick={() => void scan()}>
              {busy === "scan" ? "Scanning…" : "Scan for lights"}
            </Button>
          </div>
          {found?.length === 0 && (
            <p role="status">No lights found. Check LAN Control or enter the light’s IP address.</p>
          )}
          {found?.map((f) => {
            const added = lights.some((l) => l.address === f.address);
            return (
              <div className="ta-lights__row" key={f.address}>
                <span>
                  {f.model} · {f.address}
                </span>
                <Button
                  size="sm"
                  disabled={disabled || added}
                  aria-label={`Add ${f.model} at ${f.address}`}
                  onClick={() => add(f.address, f.model)}
                >
                  {added ? "Added" : "Add"}
                </Button>
              </div>
            );
          })}
          <div className="ta-lights__address">
            <TextField
              label="Light IP address"
              placeholder="192.168.1.24"
              value={address}
              autoComplete="off"
              maxLength={15}
              onChange={(e) => setAddress(e.target.value)}
              {...editText?.("lightAddress", address, setAddress)}
            />
            <Button
              disabled={disabled || !address.trim()}
              onClick={() => add(address.trim(), "Govee light")}
            >
              Add by IP
            </Button>
          </div>
          {scope === "app" && (
            <p className="ta-secondary">
              To choose a specific direct receiver, connect to it first. Set up shared receivers on
              the server.
            </p>
          )}
        </>
      )}
      {readError && <p role="alert">{readError}</p>}
      {!edit && problem}
      <Dialog
        open={edit !== null}
        onClose={cancel}
        title={existing ? `Edit ${saved?.name}` : "Add light"}
        className="ta-lights-dialog"
        actions={
          <>
            {removeButton}
            {cancelButton}
            {saveButton}
          </>
        }
      >
        <div className="ta-lights">
          {fields}
          {problem}
        </div>
      </Dialog>
    </div>
  );
}

export function LightingSettings(props: Props) {
  const [expanded, setExpanded] = useState(false);
  return (
    <div className="ta-lights">
      <div className="ta-lights__row">
        <div>
          <h2 className={props.scope === "tv" ? "tv-row__title" : "ta-title"}>Govee lighting</h2>
          <p className="ta-secondary">
            {props.scope === "server"
              ? "Follow music on a shared receiver."
              : props.scope === "tv"
                ? "Follow music playing on this TV."
                : "Follow music on this device or a direct cast."}
          </p>
        </div>
        <Button
          icon={<LampFloor size={18} />}
          aria-expanded={expanded}
          onClick={() => setExpanded(!expanded)}
        >
          {expanded ? "Close" : "Manage lights"}
        </Button>
      </div>
      {expanded && <LightPanel {...props} />}
    </div>
  );
}

/**
 * Quick controls for the lights that follow one receiver: one mode, brightness
 * and smoothing for all of them. Shows nothing when no light is assigned to any
 * of `targets`. Each change is applied to the latest saved settings, so edits
 * made elsewhere are kept.
 */
export function LightControls({ api, targets }: { api: LightingApi; targets: string[] }) {
  const [status, setStatus] = useState<LightingStatus | null>(null);
  const [draft, setDraft] = useState<Partial<GoveeLight> | null>(null);
  const [error, setError] = useState("");
  const timer = useRef<number | undefined>(undefined);
  const heading = useId();
  const key = targets.join("\n");
  useEffect(() => {
    if (draft) return;
    let live = true;
    const update = () =>
      void api.get().then(
        (data) => {
          if (live) setStatus(data);
        },
        (e: unknown) => {
          if (live) setError(message(e));
        },
      );
    update();
    const poll = window.setInterval(() => {
      if (!document.hidden) update();
    }, 2500);
    return () => {
      live = false;
      window.clearInterval(poll);
    };
  }, [api, key, draft]);
  useEffect(() => () => window.clearTimeout(timer.current), []);

  const mine = (status?.lights ?? []).filter((l) => targets.includes(l.target));
  const [only] = mine;
  if (!only) return error ? <p role="alert">{error}</p> : null;
  const first = { ...only, ...draft };

  const save = async (patch: Partial<GoveeLight>) => {
    setError("");
    try {
      const latest = await api.get();
      setStatus(
        await api.save(
          latest.lights.map((l) => (targets.includes(l.target) ? { ...l, ...patch } : l)),
        ),
      );
    } catch (e) {
      setError(message(e));
    } finally {
      setDraft(null);
    }
  };
  const change = (patch: Partial<GoveeLight>, wait: number) => {
    const next = { ...draft, ...patch };
    setDraft(next);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => void save(next), wait);
  };

  const activity = mine.map((l) => status?.activity[l.address]).filter((a) => a != null);
  const problem = activity.find((a) => a.error)?.error;
  const state = problem ?? (activity[0] && states[activity[0].state]);
  const names = mine.length === 1 ? only.name : `${mine.length} lights`;
  return (
    <section className="ta-light-controls" aria-labelledby={heading}>
      <div className="ta-light-controls__head">
        <div>
          <h2 id={heading} className="ta-title">
            Lights
          </h2>
          <p className="ta-secondary">
            {names}
            {state && ` · ${state}`}
          </p>
        </div>
        <Segmented
          label="Lighting mode"
          options={modes}
          value={first.mode}
          onChange={(mode) => change({ mode }, 0)}
        />
      </div>
      {first.mode !== "off" && (
        <div className="ta-room-row">
          <span className="ta-secondary">Brightness</span>
          <Slider
            label="Light brightness"
            min={1}
            max={100}
            value={first.brightness}
            valueText={`${first.brightness}%`}
            onChange={(brightness) => change({ brightness }, 400)}
          />
          <span className="ta-data">{first.brightness}%</span>
        </div>
      )}
      {first.mode === "reactive" && (
        <div className="ta-room-row">
          <span className="ta-secondary">Smoothing</span>
          <Slider
            label="Light smoothing"
            max={100}
            value={first.smoothing}
            valueText={`${first.smoothing}%`}
            onChange={(smoothing) => change({ smoothing }, 400)}
          />
          <span className="ta-data">{first.smoothing}%</span>
        </div>
      )}
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
