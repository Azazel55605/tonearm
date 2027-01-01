/** What the search in the sidebar can find: pages, and the settings and actions on them. */
import { alike, foldText, reveal } from "@tonearm/design";
import type { Page } from "./usePage";

export interface Place {
  page: Page;
  /** Its text on the page, exactly as shown there. */
  label: string;
  /** The library view it's in. */
  tab?: string;
  /** The card that holds it, when it only shows once that card is set up or opened. */
  card?: string;
  /** Other words people may look for. */
  words?: string;
}

export const PLACES: Place[] = [
  { page: "overview", label: "Recently added" },
  { page: "library", label: "Artists", tab: "Artists" },
  {
    page: "library",
    label: "Folders",
    tab: "Folders",
    words: "play order shuffle leave out of mixes",
  },
  {
    page: "library",
    label: "Editions",
    tab: "Editions",
    words: "duplicates versions group albums remaster",
  },
  {
    page: "library",
    label: "Health",
    tab: "Health",
    words: "problems broken files missing tags findings",
  },
  { page: "scans", label: "Library folders", words: "add music path exclude root directory" },
  { page: "scans", label: "Scan now", words: "rescan refresh index" },
  { page: "scans", label: "Full rescan", words: "scan read everything again" },
  { page: "scans", label: "Recent scans", words: "history errors log" },
  { page: "scans", label: "Online metadata", words: "musicbrainz covers tags lookup release" },
  {
    page: "scans",
    label: "AcoustID",
    card: "Online metadata",
    words: "fingerprint identify application key user key missing tags",
  },
  { page: "scans", label: "People", words: "credits artists musicians performers profile" },
  { page: "scans", label: "Artist origins", words: "map places countries location" },
  { page: "providers", label: "TuneIn Radio", words: "radio stations streaming" },
  { page: "providers", label: "TIDAL", words: "streaming account" },
  { page: "providers", label: "YouTube Music", words: "streaming account cookie quality" },
  { page: "providers", label: "SUNSHINE LIVE", words: "radio dance" },
  { page: "providers", label: "ORF Sound", words: "radio austria" },
  { page: "providers", label: "ARD Sounds", words: "radio germany" },
  { page: "providers", label: "Internet Archive", words: "concerts live recordings" },
  { page: "providers", label: "Podcasts", words: "shows episodes feeds" },
  { page: "providers", label: "Discogs", words: "releases personal access token collection" },
  { page: "users", label: "Add user", words: "account password role person family invite" },
  {
    page: "receivers",
    label: "Saved receivers",
    words:
      "chromecast upnp dlna speakers tv audio format sample rate video quality encoder visualizer display",
  },
  { page: "receivers", label: "Govee lighting", words: "lights lamps" },
  {
    page: "receivers",
    label: "Discover receivers",
    words: "chromecast upnp dlna find network scan",
  },
  { page: "receivers", label: "Add by address", words: "ip receiver manual" },
  {
    page: "receivers",
    label: "Sendspin and browsers",
    words: "synchronized sync pair browser players",
  },
  { page: "integrations", label: "Home Assistant", words: "smart home automation pair pairing" },
  {
    page: "settings",
    label: "Theme and surfaces",
    words: "appearance dark light colour glass grain",
  },
  {
    page: "settings",
    label: "Glass surfaces",
    words: "transparency blur grain advanced",
  },
  { page: "settings", label: "Backups", words: "restore snapshot schedule database save export" },
];

/** Places that match every word, best first. Pages themselves are matched by the caller's names. */
export function findPlaces(query: string, pages: { id: Page; label: string }[]): Place[] {
  const words = foldText(query).split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  const all: Place[] = [...pages.map((p) => ({ page: p.id, label: p.label })), ...PLACES];
  const pageName = (p: Place) => pages.find((x) => x.id === p.page)?.label ?? "";
  const find = (wanted: string[][]) => {
    const has = (text: string) =>
      wanted.every((any) => any.some((w) => foldText(text).includes(w)));
    const named = all.filter((p) => has(p.label));
    const about = all.filter(
      (p) => !named.includes(p) && has([p.label, p.words, pageName(p)].join(" ")),
    );
    return [...named, ...about];
  };
  const exact = find(words.map((w) => [w]));
  return exact.length ? exact : find(words.map(alike));
}

const text = (el: Element) => el.textContent?.trim() ?? "";

function locate(label: string): HTMLElement | undefined {
  const inside = document.querySelector(".admin-page");
  const match = [
    ...(inside?.querySelectorAll<HTMLElement>(
      "h2, h3, summary, button, .ta-field__label, .ta-check__text > span",
    ) ?? []),
  ].find((el) => text(el) === label);
  // A heading stands for its card, a name for its control.
  const whole = match?.matches("h2, h3") ? "section, article, li" : ".ta-field, .ta-check";
  return match?.closest<HTMLElement>(whole) ?? match;
}

/**
 * Marks a place once its page has loaded. Gives up after a few seconds: the
 * page is open by then, and a card that isn't there can't be marked.
 */
export function showPlace(place: Place): () => void {
  const target = place.tab ?? place.label;
  const attempt = () => {
    if (place.tab) {
      const tab = [...document.querySelectorAll<HTMLElement>(".admin-page [role=tab]")].find(
        (el) => text(el) === target,
      );
      tab?.click();
      tab?.focus();
      return !!tab;
    }
    const el = locate(target);
    if (el) reveal(el);
    return !!el;
  };
  if (attempt()) return () => undefined;
  const observer = new MutationObserver(() => {
    if (attempt()) stop();
  });
  const timer = setTimeout(() => {
    stop();
    const card = place.card && locate(place.card);
    if (card) reveal(card);
  }, 4000);
  const stop = () => {
    observer.disconnect();
    clearTimeout(timer);
  };
  observer.observe(document.body, { subtree: true, childList: true });
  return stop;
}
