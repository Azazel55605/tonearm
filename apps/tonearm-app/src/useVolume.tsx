/**
 * One volume model for whatever is playing: the desktop engine's software level
 * while playing here, or the receiver's own level while casting. Android keeps
 * its hardware volume for local playback. Native Connect players set their
 * own level. Sendspin groups expose a server fader. See docs/sendspin.md.
 */
import { hasConnectVolume } from "./sendspinBridge";
import { useEffect, useRef, useState } from "react";
import { Dialog, VolumeButton, VolumePanel } from "@tonearm/design";
import { inTauri, volume as desktopVolume, type DesktopVolume } from "./bridge";
import type { CastRoute } from "./useCastPlayer";

export interface VolumeModel {
  kind: "local" | "receiver";
  /** What the level applies to, e.g. a receiver's name. */
  name: string;
  /** "Volume", or "Group volume" for Sonos and Sendspin groups. */
  label: string;
  /** 0–100, including a drag that hasn't been confirmed yet. */
  level: number;
  /** Undefined when the output can't report or change mute. */
  muted: boolean | undefined;
  disabled: boolean;
  onLevel: (level: number) => void;
  onMuted: ((muted: boolean) => void) | undefined;
  /** Receivers only: relative steps against the receiver's current reading. */
  onStep: ((delta: number) => void) | undefined;
}

/** A slider that only reports changes is saved this long after the last one. */
const SETTLE_MS = 200;
/** How long a sent receiver level shows before falling back to what the receiver reports. */
const CONFIRM_MS = 2500;

function useDesktopVolume(enabled: boolean) {
  const [value, setValue] = useState<DesktopVolume | null>(null);
  // A drag that started while muted unmutes, in the preview and in the saved value.
  const [drag, setDrag] = useState<{ level: number; unmute: boolean } | null>(null);
  const inFlight = useRef(false);
  const pending = useRef<{ level: number; muted?: false } | null>(null);
  const settle = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  useEffect(() => {
    if (!enabled || !inTauri()) return;
    let active = true;
    let off: (() => void) | undefined;
    void desktopVolume
      .listen((v) => {
        if (active) setValue(v);
      })
      .then(
        (unlisten) => {
          if (active) off = unlisten;
          else unlisten();
        },
        () => undefined,
      );
    void desktopVolume.get().then(
      (v) => {
        if (active) setValue(v);
      },
      // Only desktop builds register the volume commands.
      () => undefined,
    );
    return () => {
      active = false;
      off?.();
      clearTimeout(settle.current);
      pending.current = null;
    };
  }, [enabled]);

  // One preview at a time; while it runs only the newest level waits.
  const preview = (change: { level: number; muted?: false }) => {
    if (inFlight.current) {
      pending.current = change;
      return;
    }
    inFlight.current = true;
    void desktopVolume
      .set(change, false)
      .catch(() => undefined)
      .finally(() => {
        inFlight.current = false;
        const next = pending.current;
        pending.current = null;
        if (next) preview(next);
      });
  };

  if (!enabled || !value) return null;
  return {
    level: drag?.level ?? value.level,
    muted: drag?.unmute ? false : value.muted,
    onLevel: (level: number) => {
      const unmute = drag ? drag.unmute : value.muted;
      const change = unmute ? { level, muted: false as const } : { level };
      setDrag({ level, unmute });
      preview(change);
      clearTimeout(settle.current);
      settle.current = setTimeout(() => {
        pending.current = null;
        void desktopVolume.set(change).then(
          (v) => {
            setValue(v);
            setDrag(null);
          },
          () => setDrag(null),
        );
      }, SETTLE_MS);
    },
    onMuted: (muted: boolean) => {
      void desktopVolume.set({ muted }).then(setValue, () => undefined);
    },
  };
}

interface ReceiverDrag {
  level: number;
  /** The output and volume scope the gesture began on. */
  target: CastRoute["target"];
  group: boolean;
  sent: boolean;
}

function useReceiverVolume(route: CastRoute) {
  const [drag, setDrag] = useState<ReceiverDrag | null>(null);
  const [seen, setSeen] = useState(route.volume);
  const settle = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const confirm = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  // Keep a sent level until the receiver reports it, so the thumb doesn't jump back.
  if (route.volume !== seen) {
    setSeen(route.volume);
    if (drag?.sent && route.volume === drag.level) setDrag(null);
  }
  // A gesture belongs to the output where it began: another output shows its own reading.
  const own =
    drag && drag.target === route.target && drag.group === route.volumeIsGroup ? drag : null;
  useEffect(
    () => () => {
      clearTimeout(settle.current);
      clearTimeout(confirm.current);
    },
    [route.target, route.volumeIsGroup],
  );

  return {
    level: own?.level ?? route.volume ?? 0,
    muted: own && route.muted ? false : route.muted,
    onLevel: (level: number) => {
      setDrag({ level, target: route.target, group: route.volumeIsGroup, sent: false });
      clearTimeout(settle.current);
      clearTimeout(confirm.current);
      const unmute = route.muted === true;
      settle.current = setTimeout(() => {
        route.setVolume(level);
        if (unmute) route.setMuted(false);
        setDrag((d) => (d?.level === level ? { ...d, sent: true } : d));
        confirm.current = setTimeout(
          () => setDrag((d) => (d?.sent && d.level === level ? null : d)),
          CONFIRM_MS,
        );
      }, SETTLE_MS);
    },
    onMuted: route.muted === undefined ? undefined : (muted: boolean) => route.setMuted(muted),
    onStep: (delta: number) => {
      clearTimeout(settle.current);
      clearTimeout(confirm.current);
      setDrag(null);
      route.adjustVolume(delta);
    },
  };
}

/**
 * @param localVolume the engine's software volume applies here (desktop builds).
 * @param localName the local output's name.
 */
export function useVolume(
  route: CastRoute,
  localVolume: boolean,
  localName: string,
): VolumeModel | null {
  const target = route.target;
  const local = useDesktopVolume(localVolume);
  const receiver = useReceiverVolume(route);
  if (!target) {
    if (!local) return null;
    return {
      kind: "local",
      name: localName,
      label: "Volume",
      level: local.level,
      muted: local.muted,
      disabled: false,
      onLevel: local.onLevel,
      onMuted: local.onMuted,
      onStep: undefined,
    };
  }
  // Native players keep their own volume policy. Groups and browser tabs expose a fader.
  if ((target.kind === "connect" && !hasConnectVolume(target.id)) || route.volume === null)
    return null;
  return {
    kind: "receiver",
    name: target.device.name,
    label: route.volumeIsGroup ? "Group volume" : "Volume",
    level: receiver.level,
    muted: receiver.muted,
    disabled: route.busy,
    onLevel: receiver.onLevel,
    onMuted: receiver.onMuted,
    onStep: receiver.onStep,
  };
}

/** Phones: the speaker button and the sheet it opens. */
export function VolumeSheetButton({ model, compact }: { model: VolumeModel; compact?: boolean }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <VolumeButton
        level={model.level}
        muted={model.muted}
        name={model.name}
        disabled={model.disabled}
        compact={compact}
        onOpen={() => setOpen(true)}
      />
      <Dialog
        open={open}
        onClose={() => setOpen(false)}
        title={model.name}
        variant="sheet"
        swipeToClose
        className="app-volume-sheet"
      >
        {open && (
          <VolumePanel
            label={model.label}
            level={model.level}
            muted={model.muted}
            disabled={model.disabled}
            onLevel={model.onLevel}
            onMuted={model.onMuted}
            onStep={model.onStep}
          />
        )}
      </Dialog>
    </>
  );
}
