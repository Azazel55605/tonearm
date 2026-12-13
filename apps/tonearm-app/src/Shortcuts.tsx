import { useEffect, useEffectEvent, useState } from "react";
import { Button, Glass, IconButton } from "@tonearm/design";
import { ChevronDown, X } from "lucide-react";

const labels = {
  playPause: "Play or pause",
  previous: "Previous track",
  next: "Next track",
  back: "Back 10 seconds",
  forward: "Forward 10 seconds",
  shuffle: "Shuffle",
  repeat: "Cycle repeat",
  room: "Open or close listening room",
  visualizer: "Open detached visualizer",
  mini: "Open mini player",
};
export type Shortcut = keyof typeof labels;
export type Bindings = Record<Shortcut, string>;
export const defaultBindings: Bindings = {
  playPause: "Space",
  previous: "Shift+ArrowLeft",
  next: "Shift+ArrowRight",
  back: "ArrowLeft",
  forward: "ArrowRight",
  shuffle: "S",
  repeat: "R",
  room: "F",
  visualizer: "V",
  mini: "M",
};
const actions = Object.keys(labels) as Shortcut[];

const keyNames: Record<string, string> = {
  ArrowLeft: "←",
  ArrowRight: "→",
  ArrowUp: "↑",
  ArrowDown: "↓",
  PageUp: "Page Up",
  PageDown: "Page Down",
};

/** How a stored chord reads on screen: "Shift+ArrowLeft" becomes "Shift + ←". */
export function shortcutText(chord: string): string {
  return chord
    .split("+")
    .map((part) => keyNames[part] ?? part)
    .join(" + ");
}

export function chord(e: KeyboardEvent): string | null {
  if (e.isComposing || e.defaultPrevented || e.getModifierState?.("AltGraph")) return null;
  let key = e.key;
  if (key === " ") key = "Space";
  else if (key.length === 1 && key !== "+") key = key.toUpperCase();
  else if (!/^(Arrow(Left|Right|Up|Down)|F([1-4]|[6-9]|10|11)|Home|End|PageUp|PageDown)$/.test(key))
    return null;
  return [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Meta", key]
    .filter(Boolean)
    .join("+");
}

export function useShortcuts(enabled: boolean, bindings: Bindings, perform: (a: Shortcut) => void) {
  const handle = useEffectEvent((event: KeyboardEvent) => {
    const target = event.target instanceof Element ? event.target : null;
    if (
      target?.closest(
        "input,textarea,select,[contenteditable],[role=combobox],[role=textbox],[role=slider],[role=menu],[role=listbox],[data-capture]",
      )
    )
      return;
    // SelectField keeps its closed listbox mounted, including in the library
    // under Now Playing. Only visible popups should own the keyboard.
    if (
      document.querySelector("dialog[open]:not(.app-room)") ||
      [...document.querySelectorAll("[role=menu], [role=listbox]")].some(
        (el) => el.getClientRects().length,
      )
    )
      return;
    if (
      target?.closest("button,a,[role=button],[role=tab],[role=radio]") &&
      (event.key === " " || event.key.startsWith("Arrow"))
    )
      return;
    const key = chord(event);
    const action = key && actions.find((a) => bindings[a] === key);
    if (!action) return;
    event.preventDefault();
    if (!event.repeat || action === "back" || action === "forward") perform(action);
  });
  useEffect(() => {
    if (!enabled) return;
    const listener = (e: KeyboardEvent) => handle(e);
    window.addEventListener("keydown", listener);
    return () => window.removeEventListener("keydown", listener);
  }, [enabled]);
}

export function ShortcutSettings({
  bindings,
  change,
}: {
  bindings: Bindings;
  change: (b: Bindings) => void;
}) {
  const [recording, setRecording] = useState<Shortcut | null>(null);
  const [error, setError] = useState("");
  const record = (a: Shortcut | null) => {
    setRecording(a);
    setError("");
  };
  const save = (a: Shortcut, k: string) => {
    const used = k && actions.find((other) => a !== other && bindings[other] === k);
    if (used) {
      setError(`${shortcutText(k)} is already assigned to “${labels[used]}”.`);
      return;
    }
    change({ ...bindings, [a]: k });
    record(null);
  };
  return (
    <Glass as="section" className="app-playback-settings" aria-label="Keyboard shortcuts">
      <details className="app-shortcuts">
        <summary>
          <h2 className="ta-title">Keyboard shortcuts</h2>
          <ChevronDown size={20} aria-hidden="true" />
        </summary>
        <p className="ta-secondary">
          Choose a key, then press the new shortcut. Escape cancels. Shortcuts work in the main
          window.
        </p>
        {actions.map((a) => (
          <div className="app-shortcut" key={a}>
            <span>{labels[a]}</span>
            <Button
              size="sm"
              data-capture=""
              aria-label={`Change shortcut for ${labels[a]}`}
              aria-pressed={recording === a}
              onClick={() => record(recording === a ? null : a)}
              onBlur={() => record(null)}
              onKeyDown={(e) => {
                if (recording !== a || e.key === "Tab") return;
                e.stopPropagation();
                const k = chord(e.nativeEvent);
                e.preventDefault();
                if (e.key === "Escape") record(null);
                else if (e.key === "Delete" || e.key === "Backspace") save(a, "");
                else if (k) save(a, k);
                else if (!["Alt", "Shift", "Control", "Meta"].includes(e.key))
                  setError("Choose another key.");
              }}
            >
              {recording === a ? "Press keys…" : bindings[a] ? shortcutText(bindings[a]) : "Off"}
            </Button>
            <IconButton
              label={`Clear shortcut for ${labels[a]}`}
              icon={<X size={16} />}
              disabled={!bindings[a]}
              onClick={() => save(a, "")}
            />
            {recording === a && error && <p role="alert">{error}</p>}
          </div>
        ))}
        <Button
          size="sm"
          onClick={() => {
            change(defaultBindings);
            record(null);
          }}
        >
          Reset shortcuts
        </Button>
      </details>
    </Glass>
  );
}
