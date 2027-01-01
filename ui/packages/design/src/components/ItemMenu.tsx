import {
  Fragment,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
  type ReactNode,
} from "react";
import { MoreHorizontal } from "lucide-react";
import { cx } from "../util";
import { Artwork } from "./Artwork";
import { IconButton } from "./Button";
import { Dialog } from "./Dialog";

/** Where a menu was asked for, and whether by touch (which opens a sheet). */
export interface MenuPoint {
  x: number;
  y: number;
  touch: boolean;
}

export interface MenuAction {
  label: string;
  icon?: ReactNode;
  onSelect: () => void;
  disabled?: boolean;
  /** Short note shown after the label, e.g. why it's disabled. */
  hint?: string;
}

/** Long-press length on touch screens. */
export const LONG_PRESS_MS = 450;
/** Moving further than this cancels a long-press, so scrolling never opens a menu. */
const SLOP_PX = 10;

/**
 * Right-click, long-press (touch and pen) and the Menu key or Shift+F10 on one
 * element. The tap that ends a long-press doesn't also activate the element.
 */
export function useMenuTrigger(onMenu: ((at: MenuPoint) => void) | undefined) {
  const press = useRef<{ x: number; y: number; timer: ReturnType<typeof setTimeout> } | null>(null);
  const fired = useRef(false);
  const cancel = () => {
    if (press.current) clearTimeout(press.current.timer);
    press.current = null;
  };
  if (!onMenu) return {};
  return {
    "data-menu-trigger": "",
    onPointerDown: (e: PointerEvent<HTMLElement>) => {
      fired.current = false;
      cancel();
      if (e.pointerType === "mouse" || !e.isPrimary) return;
      const x = e.clientX;
      const y = e.clientY;
      press.current = {
        x,
        y,
        timer: setTimeout(() => {
          press.current = null;
          fired.current = true;
          navigator.vibrate?.(10);
          onMenu({ x, y, touch: true });
        }, LONG_PRESS_MS),
      };
    },
    onPointerMove: (e: PointerEvent<HTMLElement>) => {
      const p = press.current;
      if (p && Math.hypot(e.clientX - p.x, e.clientY - p.y) > SLOP_PX) cancel();
    },
    onPointerUp: cancel,
    onPointerCancel: cancel,
    onClickCapture: (e: MouseEvent<HTMLElement>) => {
      if (!fired.current) return;
      fired.current = false;
      e.preventDefault();
      e.stopPropagation();
    },
    onContextMenu: (e: MouseEvent<HTMLElement>) => {
      e.preventDefault();
      if (fired.current) return;
      // Touch browsers send this on a long-press too; it may beat the timer.
      const touch = press.current !== null;
      cancel();
      fired.current = touch;
      onMenu({ x: e.clientX, y: e.clientY, touch });
    },
    onKeyDown: (e: KeyboardEvent<HTMLElement>) => {
      if (e.key !== "ContextMenu" && !(e.shiftKey && e.key === "F10")) return;
      e.preventDefault();
      const r = e.currentTarget.getBoundingClientRect();
      onMenu({ x: r.left + 16, y: r.bottom, touch: false });
    },
  };
}

/** The "⋯" button that opens an item's menu below itself. */
export function MenuButton({
  label,
  onMenu,
  className,
  variant = "ghost",
  reveal = false,
}: {
  label: string;
  onMenu: (at: MenuPoint) => void;
  className?: string;
  variant?: "ghost" | "glass";
  /** In a track row: shown only while the row is hovered or focused (with a mouse). */
  reveal?: boolean;
}) {
  return (
    <IconButton
      size="sm"
      variant={variant}
      data-reveal={reveal || undefined}
      label={label}
      aria-haspopup="menu"
      className={cx("ta-menu-button", className)}
      icon={<MoreHorizontal size={18} />}
      onClick={(e) => {
        e.stopPropagation();
        const r = e.currentTarget.getBoundingClientRect();
        onMenu({ x: r.left, y: r.bottom + 4, touch: false });
      }}
    />
  );
}

export interface ItemMenuProps {
  open: boolean;
  onClose: () => void;
  title: string;
  subtitle?: string | undefined;
  artUrl?: string | undefined;
  /** Seed for the placeholder cover; leave out for no cover. */
  seed?: string | undefined;
  /** Actions in groups, separated by a hairline. */
  groups: MenuAction[][];
  /** Where to open a compact menu. Touch or no point opens a bottom sheet. */
  at: MenuPoint | null;
  /** Always use the sheet, e.g. on phones. */
  sheet?: boolean;
}

const enabledItems = (el: HTMLElement) => [
  ...el.querySelectorAll<HTMLButtonElement>("[role=menuitem]:not(:disabled)"),
];

function moveFocus(e: KeyboardEvent<HTMLElement>) {
  const items = enabledItems(e.currentTarget);
  if (!items.length) return;
  const i = items.indexOf(document.activeElement as HTMLButtonElement);
  const next =
    e.key === "ArrowDown"
      ? items[(i + 1) % items.length]
      : e.key === "ArrowUp"
        ? items[(i - 1 + items.length) % items.length]
        : e.key === "Home"
          ? items[0]
          : e.key === "End"
            ? items.at(-1)
            : null;
  if (!next) return;
  e.preventDefault();
  next.focus();
}

function Actions({
  groups,
  label,
  onClose,
}: {
  groups: MenuAction[][];
  label: string;
  onClose: () => void;
}) {
  const shown = groups.filter((g) => g.length);
  return (
    <div className="ta-menu__list" role="menu" aria-label={label} onKeyDown={moveFocus}>
      {shown.map((group, gi) => (
        <Fragment key={gi}>
          {gi > 0 && <div role="separator" className="ta-menu__separator" />}
          {group.map((a, i) => (
            <button
              // By position: a label can change while the menu is open (download progress).
              key={i}
              type="button"
              role="menuitem"
              className="ta-menu__item"
              disabled={a.disabled}
              onClick={() => {
                onClose();
                a.onSelect();
              }}
            >
              {a.icon && (
                <span className="ta-menu__icon" aria-hidden="true">
                  {a.icon}
                </span>
              )}
              <span className="ta-menu__label">{a.label}</span>
              {a.hint && <span className="ta-menu__hint ta-tertiary">{a.hint}</span>}
            </button>
          ))}
        </Fragment>
      ))}
    </div>
  );
}

/**
 * Shows the menu above everything and returns how to close it. Not with `showModal`: that makes
 * the page inert, and web views then restyle every element on it, which took most of a second
 * with a thousand albums loaded. The layer covers the page instead, and the component handles
 * the keyboard.
 */
function showLayer(el: HTMLDialogElement): () => void {
  const covered = [...document.querySelectorAll("dialog[open]")].some((d) => !d.contains(el));
  // Over a modal dialog elsewhere on the page only another modal one can be used.
  if (covered || !el.showPopover) {
    if (!el.open) el.showModal?.();
    return () => {
      if (el.open) el.close?.();
    };
  }
  const before = document.activeElement;
  // Set here, not in the markup: without popover support the attribute could only hide it.
  el.popover = "manual";
  el.showPopover();
  enabledItems(el)[0]?.focus({ preventScroll: true });
  return () => {
    // React may have removed the focused action already, which leaves the focus on the page.
    const active = document.activeElement;
    const focused = !active || active === document.body || el.contains(active);
    if (el.isConnected) el.hidePopover();
    el.removeAttribute("popover");
    if (focused && before instanceof HTMLElement) before.focus({ preventScroll: true });
  };
}

/** What can be done with a library item: a compact menu at the pointer, or a sheet on touch. */
export function ItemMenu({
  open,
  onClose,
  title,
  subtitle,
  artUrl,
  seed,
  groups,
  at,
  sheet = false,
}: ItemMenuProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const asSheet = sheet || !at || at.touch;
  const shown = open && !asSheet;

  useLayoutEffect(() => {
    if (shown && ref.current) return showLayer(ref.current);
  }, [shown]);

  useLayoutEffect(() => {
    const el = menu.current;
    if (!shown || !el || !at) return;
    const r = el.getBoundingClientRect();
    const gap = 8;
    const left = Math.max(gap, Math.min(at.x, window.innerWidth - r.width - gap));
    const top = at.y + r.height > window.innerHeight - gap ? Math.max(gap, at.y - r.height) : at.y;
    el.style.left = `${left}px`;
    el.style.top = `${top}px`;
  }, [shown, at]);

  // On the window: a click on a disabled action can take the focus out of the menu.
  const onKey = useEffectEvent((e: globalThis.KeyboardEvent) => {
    if (e.key !== "Escape" && e.key !== "Tab") return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") return onClose();
    const items = ref.current ? enabledItems(ref.current) : [];
    const i = items.indexOf(document.activeElement as HTMLButtonElement);
    const next = e.shiftKey ? (i > 0 ? i - 1 : items.length - 1) : (i + 1) % items.length;
    items[next]?.focus();
  });
  useEffect(() => {
    if (!shown) return;
    const listener = (e: globalThis.KeyboardEvent) => onKey(e);
    window.addEventListener("keydown", listener, true);
    return () => window.removeEventListener("keydown", listener, true);
  }, [shown]);

  if (asSheet) {
    return (
      <Dialog
        open={open}
        onClose={onClose}
        title={title}
        variant="sheet"
        swipeToClose
        className="ta-item-sheet"
      >
        {(subtitle || seed) && (
          <div className="ta-item-sheet__head">
            {seed && <Artwork src={artUrl} seed={seed} alt="" className="ta-item-sheet__art" />}
            {subtitle && <p className="ta-secondary">{subtitle}</p>}
          </div>
        )}
        <Actions groups={groups} label={title} onClose={onClose} />
      </Dialog>
    );
  }

  return (
    <dialog
      ref={ref}
      className="ta-menu-layer"
      data-open={open || undefined}
      aria-label={title}
      aria-modal="true"
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onClose={() => {
        if (open) onClose();
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        if (e.target === e.currentTarget) onClose();
      }}
    >
      {open && (
        <div ref={menu} className="ta-menu ta-glass" data-level="thick">
          <Actions groups={groups} label={title} onClose={onClose} />
        </div>
      )}
    </dialog>
  );
}
