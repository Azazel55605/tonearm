import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { ArrowLeft, ChevronRight, SearchX } from "lucide-react";
import { Button, TextField } from "@tonearm/design";

export interface SettingsCategory {
  id: string;
  label: string;
  /** One line under the name in the category list. */
  summary: string;
  icon: ReactNode;
  /** Extra words people may search for that the settings themselves don't use. */
  keywords?: string;
  content: ReactNode;
}

/** One setting found by the search. */
export interface SettingsMatch {
  category: string;
  label: string;
  hint: string;
  section: string;
  element: HTMLElement;
}

/** Labelled controls the search can find. Each design-system field carries its own label. */
const ITEM = [
  ".ta-field",
  ".ta-check",
  ".ta-slider[aria-label]",
  "[role=radiogroup][aria-label]",
  "[data-setting]",
].join(", ");

const text = (el: Element | null | undefined) => el?.textContent?.trim() ?? "";
const fold = (s: string) =>
  s
    .toLocaleLowerCase()
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "");

function labelOf(el: HTMLElement) {
  return (
    el.dataset.setting ??
    (text(el.querySelector(":scope > .ta-field__label, :scope > .ta-check__text > span")) ||
      el.getAttribute("aria-label") ||
      "")
  );
}

/**
 * Finds settings by reading the controls on the page, so the search always matches what is
 * shown: every word must appear in the setting's label or hint, or its card's title. A card
 * matches as itself when nothing inside it does, and a category by its name and keywords when
 * nothing in it does.
 */
export function findSettings(
  root: HTMLElement,
  categories: readonly Pick<SettingsCategory, "id" | "label" | "keywords">[],
  query: string,
): SettingsMatch[] {
  const words = fold(query).split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  const matches = (...parts: string[]) => {
    const haystack = fold(parts.join(" "));
    return words.every((w) => haystack.includes(w));
  };
  const found: SettingsMatch[] = [];
  for (const category of categories) {
    const box = root.querySelector<HTMLElement>(`[data-settings-category="${category.id}"]`);
    if (!box) continue;
    const start = found.length;
    for (const card of box.querySelectorAll<HTMLElement>("section")) {
      const title = text(card.querySelector(":scope > .ta-title, :scope > header .ta-title"));
      const before = found.length;
      for (const el of card.querySelectorAll<HTMLElement>(ITEM)) {
        if (el.parentElement?.closest(ITEM)) continue;
        if (el.closest("section") !== card) continue;
        const label = labelOf(el);
        const hint = text(el.querySelector(".ta-field__hint, .ta-check__hint"));
        if (label && matches(label, hint, title)) {
          found.push({ category: category.id, label, hint, section: title, element: el });
        }
      }
      if (found.length === before && title && matches(title)) {
        found.push({ category: category.id, label: title, hint: "", section: "", element: card });
      }
    }
    if (found.length === start && matches(category.label, category.keywords ?? "")) {
      found.push({
        category: category.id,
        label: category.label,
        hint: "",
        section: "",
        element: box,
      });
    }
  }
  return found;
}

/** Scrolls a setting into view, opens what hides it, puts the cursor on it and marks it. */
function reveal(el: HTMLElement) {
  el.closest("details")?.setAttribute("open", "");
  el.scrollIntoView({ block: "center", behavior: "instant" });
  el.querySelector<HTMLElement>("input, select, textarea, button")?.focus({ preventScroll: true });
  el.removeAttribute("data-found");
  // Restart the mark's animation when the same setting is found twice.
  void el.offsetWidth;
  el.setAttribute("data-found", "");
  el.addEventListener("animationend", () => el.removeAttribute("data-found"), { once: true });
}

/**
 * Settings, sorted into categories. Wide windows list the categories beside the open one;
 * phones show the list first and open a category as its own screen (`category` set), so
 * Back and the swipe work as everywhere else. The search looks through every category.
 */
export function Settings({
  categories,
  category,
  highlight,
  narrow = false,
  onCategory,
  onBack,
}: {
  categories: SettingsCategory[];
  /** The open category. Wide windows fall back to the first one. */
  category?: string | undefined;
  /** A setting's label to scroll to and mark once the category shows. */
  highlight?: string | undefined;
  narrow?: boolean;
  /** Opens a category, optionally marking one of its settings. */
  onCategory: (id: string, highlight?: string) => void;
  /** Phones: back to the category list. */
  onBack?: (() => void) | undefined;
}) {
  const [query, setQuery] = useState("");
  const [seen, setSeen] = useState<ReadonlySet<string>>(new Set());
  const [matches, setMatches] = useState<SettingsMatch[]>([]);
  const root = useRef<HTMLDivElement>(null);
  const open = categories.find((c) => c.id === category) ?? (narrow ? undefined : categories[0]);
  const searching = !!query.trim() && !(narrow && open);

  // Read the controls after every change to the page, not only the query: a card that loads
  // its settings later still shows up.
  useEffect(() => {
    const el = root.current;
    if (!el || !searching) return;
    const update = () => setMatches(findSettings(el, categories, query));
    update();
    const observer = new MutationObserver(update);
    observer.observe(el, { subtree: true, childList: true });
    return () => observer.disconnect();
  }, [categories, query, searching]);

  // Mark a setting found by the search once its category shows.
  useLayoutEffect(() => {
    const el = root.current;
    if (!el || !highlight || !open) return;
    const box = el.querySelector<HTMLElement>(`[data-settings-category="${open.id}"]`);
    const match = [...(box?.querySelectorAll<HTMLElement>(`${ITEM}, section`) ?? [])].find(
      (item) =>
        (item.matches("section") ? text(item.querySelector(".ta-title")) : labelOf(item)) ===
        highlight,
    );
    if (match) reveal(match);
    // Only when the target changes: the categories are rebuilt on every render of the app.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [highlight, open?.id]);

  const choose = (m: SettingsMatch) => {
    setQuery("");
    const whole = m.element.hasAttribute("data-settings-category");
    if (open?.id === m.category && !narrow) {
      if (!whole) reveal(m.element);
    } else onCategory(m.category, whole ? undefined : m.label);
  };

  const search = (
    <TextField
      label="Search settings"
      hideLabel
      type="search"
      className="app-settings__search"
      placeholder="Search settings"
      value={query}
      onChange={(e) => setQuery(e.target.value)}
    />
  );

  const results = searching && (
    <section className="app-settings__results" aria-label="Search results">
      {matches.length ? (
        <ul>
          {matches.map((m, i) => {
            const where = categories.find((c) => c.id === m.category);
            return (
              <li key={`${m.category}-${m.section}-${m.label}-${i}`}>
                <button type="button" className="app-settings__result" onClick={() => choose(m)}>
                  <span className="app-settings__result-icon" aria-hidden="true">
                    {where?.icon}
                  </span>
                  <span className="app-settings__result-text">
                    <span>{m.label}</span>
                    <span className="ta-tertiary">
                      {[
                        where?.label,
                        m.section && m.section !== m.label && m.section !== where?.label
                          ? m.section
                          : "",
                      ]
                        .filter(Boolean)
                        .join(" · ")}
                    </span>
                    {m.hint && <span className="ta-secondary">{m.hint}</span>}
                  </span>
                  <ChevronRight size={16} aria-hidden="true" />
                </button>
              </li>
            );
          })}
        </ul>
      ) : (
        <p className="app-settings__empty">
          <SearchX size={18} aria-hidden="true" />
          No settings match “{query.trim()}”.
        </p>
      )}
    </section>
  );

  const list = (
    <nav className="app-settings__nav" aria-label="Settings categories">
      <ul>
        {categories.map((c) => (
          <li key={c.id}>
            <button
              type="button"
              className="app-settings__category"
              aria-current={!searching && open?.id === c.id ? "page" : undefined}
              onClick={() => {
                setQuery("");
                onCategory(c.id);
              }}
            >
              <span className="app-settings__category-icon" aria-hidden="true">
                {c.icon}
              </span>
              <span className="app-settings__category-text">
                <span>{c.label}</span>
                <span className="ta-tertiary">{c.summary}</span>
              </span>
              {narrow && <ChevronRight size={16} aria-hidden="true" />}
            </button>
          </li>
        ))}
      </ul>
    </nav>
  );

  // A category is built when it's first opened and then stays, hidden while another shows, so
  // each card keeps what it loaded. The search reads the page, so it builds them all.
  const wanted = categories.filter((c) => searching || c.id === open?.id || seen.has(c.id));
  if (wanted.some((c) => !seen.has(c.id))) setSeen(new Set(wanted.map((c) => c.id)));
  const panes = wanted.map((c) => (
    <div
      key={c.id}
      className="app-settings__category-pane"
      data-settings-category={c.id}
      hidden={searching || open?.id !== c.id}
    >
      {!narrow && (
        // The list beside it shows which category this is, and the first card often repeats it.
        <h2 className="ta-visually-hidden">{c.label}</h2>
      )}
      {c.content}
    </div>
  ));

  if (narrow && open) {
    return (
      <div className="app-settings app-settings--narrow" ref={root}>
        <Button
          variant="ghost"
          icon={<ArrowLeft size={16} />}
          onClick={onBack}
          className="app-back"
        >
          Settings
        </Button>
        <header className="app-head">
          <h1 className="ta-headline">{open.label}</h1>
          <p className="ta-secondary">{open.summary}</p>
        </header>
        {panes}
      </div>
    );
  }

  return (
    <div className={narrow ? "app-settings app-settings--narrow" : "app-settings"} ref={root}>
      <header className="app-head app-settings__head">
        <h1 className="ta-headline">Settings</h1>
        {search}
      </header>
      {narrow ? (
        <>
          {searching ? results : list}
          {/* Phones open a category as a screen of its own; these only feed the search, so
              they load only while someone searches. */}
          {searching && <div hidden>{panes}</div>}
        </>
      ) : (
        <div className="app-settings__body">
          {list}
          <div className="app-settings__pane">
            {results}
            {panes}
          </div>
        </div>
      )}
    </div>
  );
}
