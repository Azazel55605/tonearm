import { Component, type ReactNode, type RefObject } from "react";

/** More than this and copying the element could delay the very frame it's meant to smooth. */
const MAX_ELEMENTS = 1200;
/** Longer than any leaving animation: the copy goes even if its animation never ran. */
const GONE_MS = 600;

/**
 * Copies an element that is about to disappear, and returns a function that shows the copy
 * fading out in its place (`[data-leaving]` in the styles). React removes closed dialogs and
 * notices at once; the copy lets them leave without keeping their contents alive.
 */
function copyOf(el: HTMLElement | null): (() => void) | null {
  if (!el?.isConnected || typeof el.animate !== "function" || !("popover" in el)) return null;
  // A finger already moved it away.
  if (el.hasAttribute("data-dismissed")) return null;
  if (window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) return null;
  if (el.getElementsByTagName("*").length > MAX_ELEMENTS) return null;
  const box = el.getBoundingClientRect();
  if (!box.width || !box.height) return null;
  const copy = el.cloneNode(true) as HTMLElement;
  const scrolled = [...el.querySelectorAll("*")].map((e) => e.scrollTop);
  const drawn = el.querySelectorAll("canvas");
  return () => {
    // Still there: nothing left after all (React's development mode unmounts everything once).
    if (el.isConnected && !(el instanceof HTMLDialogElement && !el.open)) return;
    for (const e of [copy, ...copy.querySelectorAll("[id]")]) e.removeAttribute("id");
    copy.removeAttribute("open");
    copy.removeAttribute("role");
    copy.inert = true;
    copy.ariaHidden = "true";
    copy.popover = "manual";
    copy.dataset.leaving = "";
    Object.assign(copy.style, {
      left: `${box.left}px`,
      top: `${box.top}px`,
      width: `${box.width}px`,
      height: `${box.height}px`,
    });
    document.body.append(copy);
    copy.showPopover();
    [...copy.querySelectorAll("*")].forEach((e, i) => {
      if (scrolled[i]) e.scrollTop = scrolled[i];
    });
    copy.querySelectorAll("canvas").forEach((c, i) => {
      const from = drawn[i];
      if (from?.width && from.height) c.getContext("2d")?.drawImage(from, 0, 0);
    });
    const done = () => copy.remove();
    copy.addEventListener("animationend", (e) => e.target === copy && done());
    setTimeout(done, GONE_MS);
  };
}

interface LeavingProps {
  /** The element that leaves, inside `children`. */
  of: RefObject<HTMLElement | null>;
  /** Whether it shows; it also leaves when it's removed while showing. */
  open?: boolean;
  children: ReactNode;
}

/** Lets what it wraps fade out when it closes or is removed. A class, because only
 * `getSnapshotBeforeUpdate` sees the contents before React changes them. */
export class Leaving extends Component<LeavingProps> {
  private watched: HTMLElement | null = null;
  /** A copy is on its way already: closing can come from React, the browser, or both. */
  private leaving = false;

  private leave(soon: (show: () => void) => void, show = copyOf(this.props.of.current)) {
    if (!show || this.leaving) return;
    this.leaving = true;
    soon(() => {
      this.leaving = false;
      show();
    });
  }
  /** Escape, and clean-up that closes a dialog itself, close it before React knows. */
  private readonly closing = (e: Event) => {
    if ((e as ToggleEvent).newState === "closed") this.leave(requestAnimationFrame);
  };

  override componentDidMount() {
    this.watched = this.props.of.current;
    this.watched?.addEventListener("beforetoggle", this.closing);
  }
  override getSnapshotBeforeUpdate(before: LeavingProps) {
    return before.open !== false && this.props.open === false && !this.leaving
      ? copyOf(before.of.current)
      : null;
  }
  override componentDidUpdate(_: LeavingProps, __: unknown, show: (() => void) | null) {
    // After the dialog's own effect has closed it, and before the next frame.
    if (show) this.leave(requestAnimationFrame, show);
  }
  override componentWillUnmount() {
    this.watched?.removeEventListener("beforetoggle", this.closing);
    if (this.props.open !== false) this.leave(queueMicrotask);
  }
  override render() {
    return this.props.children;
  }
}
