/** The TV activity delivers D-pad presses here before WebView consumes them.
 * Keep the cursor separate from text editing so moving over a field doesn't
 * bring up the keyboard or submit the form. */
type Direction = "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown";
type Key = Direction | "Enter";
const neighbour = {
  ArrowUp: "data-tv-up",
  ArrowDown: "data-tv-down",
  ArrowLeft: "data-tv-left",
  ArrowRight: "data-tv-right",
};

declare global {
  interface Window {
    __tonearmTV?: boolean;
    __tonearmTVKey?: (key: Key) => boolean;
    __tonearmTVInput?: {
      postMessage: (json: string) => void;
      onmessage: ((event: MessageEvent<string>) => void) | null;
    };
  }
}

// On TV the native dialog owns the entire edit. The original form still
// validates and submits these values. Older WebViews use normal text fields.
export function tvTextField(
  field:
    "address" | "username" | "password" | "search" | "lightAddress" | "lightName" | "queueName",
  value: string,
  commit: (text: string) => void,
) {
  const input = window.__tonearmTVInput;
  if (!input) return {};
  return {
    readOnly: true,
    onClick() {
      if (input.onmessage) return;
      input.onmessage = ({ data }) => {
        input.onmessage = null;
        const text: unknown = JSON.parse(data);
        if (typeof text === "string") commit(text);
      };
      input.postMessage(JSON.stringify({ field, value }));
    },
  };
}

// `data-tv-stop` marks rows that only need focus so the remote can scroll to them.
const controls =
  "button, input, textarea, select, a[href], [role=button], [contenteditable=true], [data-tv-stop]";
const unavailable =
  "[hidden], [inert], [aria-hidden=true], [aria-disabled=true], :disabled, .ta-skip-link";
const editor =
  "textarea, [contenteditable=true], input:not([type=hidden],[type=range],[type=checkbox],[type=radio],[type=file],[type=button],[type=submit])";
const expanded = '[role="combobox"][aria-expanded="true"]';

function surface() {
  return (
    document.activeElement?.closest<HTMLDialogElement>("dialog[open]") ??
    [...document.querySelectorAll<HTMLDialogElement>("dialog[open]")].at(-1) ??
    document
  );
}

function sendKey(el: Element, key: string) {
  el.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
}

// A menu can open from the root of the library, where Android Back would
// otherwise leave the app. Share the existing Tauri Back listener.
export function tvPopupOpen() {
  return !!window.__tonearmTV && !!document.querySelector(`dialog[open], ${expanded}`);
}

const popupListeners = new Set<() => void>();
export function watchTvPopups(changed: () => void) {
  popupListeners.add(changed);
  return () => {
    popupListeners.delete(changed);
  };
}

export function dismissTvPopup() {
  if (!window.__tonearmTV) return false;
  const root = surface();
  const select = root.querySelector(expanded);
  if (select) sendKey(select, "Escape");
  else if (root instanceof HTMLDialogElement) root.close();
  else return false;
  return true;
}

// The input can be a transparent 1px box. Use its visible label for both
// the focus ring and distances, but send activation to the real control.
function face(el: HTMLElement) {
  if (el.matches('input[type="checkbox"], input[type="radio"]')) return el.closest("label") ?? el;
  if (el.matches('input[type="range"]')) return el.closest<HTMLElement>(".ta-seek__control") ?? el;
  return el;
}

function box(el: HTMLElement) {
  if (el.closest(unavailable)) return null;
  const visible = face(el);
  const rect = visible.getBoundingClientRect();
  if (!rect.width || !rect.height || getComputedStyle(visible).visibility !== "visible")
    return null;
  return rect;
}

/** Prefer the next control in the same row/column. Compare facing edges
 * rather than just centres, so a wide field can lead to a small button. */
function distance(from: DOMRect, to: DOMRect, direction: Direction) {
  const horizontal = direction === "ArrowLeft" || direction === "ArrowRight";
  const forward = direction === "ArrowRight" || direction === "ArrowDown";
  const [start, end, near, far] = horizontal
    ? (["left", "right", "top", "bottom"] as const)
    : (["top", "bottom", "left", "right"] as const);
  const gap = forward ? to[start] - from[end] : from[start] - to[end];
  if (gap < -1) return Infinity;
  const cross = Math.max(0, from[near] - to[far], to[near] - from[far]);
  const centres = Math.abs(to[near] + to[far] - from[near] - from[far]) / 2;
  return Math.max(0, gap) + cross * (horizontal ? 3 : 0.45) + centres * 0.25;
}

function navigate() {
  let current: HTMLElement | null = null;
  let marked: HTMLElement | null = null;
  let library: HTMLElement | null = null;

  // The IME can resize the viewport after focus has already moved. Keep
  // the field and its label above the keyboard as its height changes.
  function reveal() {
    const editing = current === document.activeElement && current?.matches(editor);
    marked?.scrollIntoView({
      block: editing ? "center" : "nearest",
      inline: "nearest",
      behavior: "instant",
    });
  }

  function mark(el: HTMLElement) {
    marked?.removeAttribute("data-tv-focus");
    current = el;
    marked = face(el);
    marked.setAttribute("data-tv-focus", "");
    if (el.closest(".app-scroll--library")) library = el;
    reveal();
  }

  function focus(el: HTMLElement) {
    if (el.matches(editor)) {
      if (document.activeElement instanceof HTMLElement && document.activeElement !== el) {
        document.activeElement.blur();
      }
    } else {
      el.focus({ preventScroll: true });
    }
    if (current !== el) mark(el);
  }

  function ensure() {
    const root = surface();
    if (library && !library.isConnected) library = null;
    // Keep the cursor on Connect during the request so a failed login
    // leaves the retry button and the error together in view.
    if (
      current &&
      root.contains(current) &&
      (box(current) || current.matches(":disabled[aria-busy=true]"))
    ) {
      return current;
    }
    const active = document.activeElement;
    const preferred = [
      active instanceof HTMLElement && active.matches(controls) ? active : null,
      root.querySelector<HTMLElement>("[data-tv-default]"),
      library,
      root.querySelector<HTMLElement>(".app-connect input, .ta-np-view button, .app-back"),
      root.querySelector<HTMLElement>(".ta-nav-item[aria-current]"),
    ];
    const available = (el: HTMLElement | null) => el && root.contains(el) && box(el);
    const first =
      preferred.find(available) ??
      [...root.querySelectorAll<HTMLElement>(controls)].find(available);
    if (first) focus(first);
    else {
      marked?.removeAttribute("data-tv-focus");
      current = marked = null;
    }
    return first;
  }

  function key(key: Key) {
    const el = ensure();
    if (!el) return false;
    if (el.matches(expanded)) {
      sendKey(el, key);
    } else if (key === "Enter") {
      if (el.matches(editor) && !el.hasAttribute("readonly")) {
        el.focus();
        return true;
      }
      el.click();
    } else if (
      el instanceof HTMLInputElement &&
      el.type === "range" &&
      (key === "ArrowLeft" || key === "ArrowRight")
    ) {
      if (key === "ArrowRight") el.stepUp();
      else el.stepDown();
      el.dispatchEvent(new Event("input", { bubbles: true }));
    } else {
      // TV rows can name a neighbour directly, so moving through a long
      // rail doesn't read layout and computed style for every mounted tile.
      const id = el.getAttribute(neighbour[key]);
      const target = id && document.getElementById(id);
      if (target && surface().contains(target) && target.matches(controls) && box(target)) {
        if (target !== el) focus(target);
        return false;
      }
      const from = face(el).getBoundingClientRect();
      // Vertical movement follows the current column, including rows just
      // outside its scrollport. Left and Right can cross into the sidebar.
      const column =
        key === "ArrowUp" || key === "ArrowDown"
          ? el.closest(".app-scroll, .ta-np-view, .ta-sidebar")
          : null;
      let next: HTMLElement | null = null;
      let best = Infinity;
      for (const candidate of surface().querySelectorAll<HTMLElement>(controls)) {
        if (el === candidate) continue;
        const to = box(candidate);
        if (!to) continue;
        const score =
          distance(from, to, key) +
          (column && !column.contains(candidate) ? window.innerHeight : 0);
        if (score < best) {
          next = candidate;
          best = score;
        }
      }
      if (next) focus(next);
    }
    return false;
  }

  function focused(e: FocusEvent) {
    if (e.target instanceof HTMLElement && e.target.matches(controls) && box(e.target))
      mark(e.target);
  }
  document.addEventListener("focusin", focused);
  window.addEventListener("resize", reveal);
  window.visualViewport?.addEventListener("resize", reveal);
  // Repair focus after an asynchronous screen change, modal or removal.
  // Coalesce React commits and ignore playback text/attribute updates.
  let frame = 0;
  let popup = tvPopupOpen();
  const observer = new MutationObserver(() => {
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      ensure();
      if (current?.matches(".app-connect button[aria-busy]")) reveal();
      const open = tvPopupOpen();
      if (popup !== open) {
        popup = open;
        for (const changed of popupListeners) changed();
      }
    });
  });
  observer.observe(document.body, {
    subtree: true,
    childList: true,
    attributeFilter: ["open", "aria-expanded", "disabled", "inert", "hidden", "aria-hidden"],
  });
  ensure();
  return {
    key,
    stop() {
      observer.disconnect();
      cancelAnimationFrame(frame);
      document.removeEventListener("focusin", focused);
      window.removeEventListener("resize", reveal);
      window.visualViewport?.removeEventListener("resize", reveal);
      marked?.removeAttribute("data-tv-focus");
    },
  };
}

export function installTvRemote() {
  let remote: ReturnType<typeof navigate> | undefined;
  function start() {
    window.__tonearmTV = true;
    document.documentElement.dataset.tv = "";
    remote = navigate();
    return remote;
  }
  if (window.__tonearmTV || window.__tonearmTVInput) start();
  // Older WebViews without document-start scripts activate on the first press.
  window.__tonearmTVKey = (key) => (remote ?? start()).key(key);
  return () => {
    remote?.stop();
    delete window.__tonearmTVKey;
    delete document.documentElement.dataset.tv;
  };
}
