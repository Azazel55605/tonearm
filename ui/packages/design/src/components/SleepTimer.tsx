import { Moon } from "lucide-react";
import { useEffect, useState } from "react";
import { Button, IconButton } from "./Button";
import { ItemMenu, type MenuAction, type MenuPoint } from "./ItemMenu";

export interface SleepTimerState {
  mode: "off" | "minutes" | "track" | "album";
  /** When a minutes timer runs out, in Unix milliseconds. */
  endsAt: number | null;
}

export type SleepChoice =
  | { mode: "minutes"; minutes: 15 | 30 | 45 | 60 }
  | { mode: "track" }
  | { mode: "album" }
  | { mode: "off" };

const MINUTES = [15, 30, 45, 60] as const;

/** What's left of a timer, e.g. "23 min" or "End of track"; null when none is set. */
export function sleepRemaining(state: SleepTimerState, now: number): string | null {
  switch (state.mode) {
    case "track":
      return "End of track";
    case "album":
      return "End of album";
    case "minutes":
      return state.endsAt === null
        ? null
        : `${Math.max(1, Math.ceil((state.endsAt - now) / 60_000))} min`;
    default:
      return null;
  }
}

/** Counts down every 15 s; remounted for every new timer so it starts from now. */
function useNow(): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 15_000);
    return () => clearInterval(t);
  }, []);
  return now;
}

const below = (el: HTMLElement): MenuPoint => {
  const r = el.getBoundingClientRect();
  return { x: r.left, y: r.bottom + 4, touch: false };
};

type Look = "ghost" | "glass";

function Running({
  state,
  variant,
  onOpen,
}: {
  state: SleepTimerState;
  variant: Look;
  onOpen: (at: MenuPoint) => void;
}) {
  const left = sleepRemaining(state, useNow()) ?? "";
  return (
    <Button
      variant={variant}
      {...(variant === "ghost" && { size: "sm" as const })}
      className="ta-sleep-timer"
      icon={<Moon size={18} />}
      aria-pressed
      aria-label={`Sleep timer: ${left}`}
      aria-haspopup="menu"
      onClick={(e) => onOpen(below(e.currentTarget))}
    >
      {left}
    </Button>
  );
}

/** The moon button in Now playing and its menu of sleep timer choices. */
export function SleepTimer({
  state,
  onChoose,
  sheet = false,
  variant = "ghost",
}: {
  state: SleepTimerState;
  onChoose: (choice: SleepChoice) => void;
  /** Open the menu as a bottom sheet, as on phones. */
  sheet?: boolean;
  /** Glass beside other glass buttons, as in Now playing on desktop. */
  variant?: Look;
}) {
  const [at, setAt] = useState<MenuPoint | null>(null);
  const [open, setOpen] = useState(false);
  const show = (point: MenuPoint) => {
    setAt(point);
    setOpen(true);
  };
  const action = (label: string, choice: SleepChoice): MenuAction => ({
    label,
    onSelect: () => onChoose(choice),
  });
  const groups: MenuAction[][] = [
    MINUTES.map((minutes) => action(`${minutes} min`, { mode: "minutes", minutes })),
    [action("End of track", { mode: "track" }), action("End of album", { mode: "album" })],
    state.mode === "off" ? [] : [action("Cancel timer", { mode: "off" })],
  ];
  return (
    <>
      {state.mode === "off" ? (
        <IconButton
          label="Sleep timer"
          variant={variant}
          icon={<Moon size={20} />}
          aria-haspopup="menu"
          onClick={(e) => show(below(e.currentTarget))}
        />
      ) : (
        <Running
          key={`${state.mode}:${state.endsAt}`}
          state={state}
          variant={variant}
          onOpen={show}
        />
      )}
      <ItemMenu
        open={open}
        onClose={() => setOpen(false)}
        title="Sleep timer"
        groups={groups}
        at={at}
        sheet={sheet}
      />
    </>
  );
}
