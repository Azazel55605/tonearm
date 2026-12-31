import type { DiscogsCredit, DiscogsRelease } from "../types/integrations";

/** Wording set by the Discogs API terms. Show it wherever their data shows. */
export const DISCOGS_NOTICE =
  "This application uses Discogs’ API but is not affiliated with, sponsored or endorsed by Discogs. ‘Discogs’ is a trademark of Zink Media, LLC.";

/** Opens an outside page where a plain link can't, such as in the native apps. */
export type OpenLink = (url: string) => void;

/** The link Discogs asks for beside each result and release. */
export function DiscogsAttribution({
  url,
  title,
  onOpen,
}: {
  url: string;
  /** Tells several of these links apart for screen readers. */
  title?: string | undefined;
  onOpen?: OpenLink | undefined;
}) {
  return (
    <a
      className="ta-discogs__link"
      href={url}
      target="_blank"
      rel="noreferrer"
      aria-label={title && `Data provided by Discogs. ${title}`}
      onClick={
        onOpen &&
        ((e) => {
          e.preventDefault();
          onOpen(url);
        })
      }
    >
      Data provided by Discogs.
    </a>
  );
}

/** Discogs numbers people who share a name, such as "Ada (2)". */
const personName = (name: string) => name.replace(/\s\(\d+\)$/, "");
const names = (people: DiscogsCredit[]) => people.map((p) => personName(p.name)).join(", ");

/** One row per role, in the release's order. */
function byRole(credits: DiscogsCredit[]) {
  const roles = new Map<string, string[]>();
  for (const c of credits) {
    const role = c.role?.trim() || "Other";
    const people = roles.get(role) ?? [];
    people.push(personName(c.name) + (c.tracks ? ` (${c.tracks})` : ""));
    roles.set(role, people);
  }
  return [...roles];
}

/** Year, format and label in one line, to tell editions apart. */
export const discogsSummary = (r: DiscogsRelease) =>
  [r.year, r.country, r.formats[0]?.name, r.labels[0]?.name].filter(Boolean).join(" · ");

/** A Discogs edition: its facts, track list and credits, with the attribution Discogs requires. */
export function DiscogsDetails({
  release: r,
  onOpen,
  heading: Heading = "h3",
}: {
  release: DiscogsRelease;
  onOpen?: OpenLink | undefined;
  heading?: "h3" | "h4";
}) {
  const facts: [string, string][] = [
    ["Artist", names(r.artists)],
    ["Released", r.released || (r.year ? String(r.year) : "")],
    ["Country", r.country ?? ""],
    [
      "Label",
      r.labels.map((l) => [l.name, l.catalogueNumber].filter(Boolean).join(" – ")).join(", "),
    ],
    [
      "Format",
      r.formats
        .map((f) =>
          [
            f.quantity && f.quantity !== "1" ? `${f.quantity} × ${f.name ?? ""}` : f.name,
            ...f.descriptions,
          ]
            .filter(Boolean)
            .join(", "),
        )
        .join(" + "),
    ],
    ["Genre", [...new Set([...r.genres, ...r.styles])].join(", ")],
  ];
  const credits = byRole(r.credits);
  return (
    <div className="ta-details ta-discogs">
      <dl>
        {facts.map(
          ([label, value]) =>
            value && (
              <div className="ta-details__row" key={label}>
                <dt>{label}</dt>
                <dd>{value}</dd>
              </div>
            ),
        )}
      </dl>
      {r.tracks.length > 0 && (
        <section className="ta-details__section">
          <Heading className="ta-label">Track list</Heading>
          <ol className="ta-discogs__tracks" role="list">
            {r.tracks.map((t, i) => {
              const own = byRole(t.credits)
                .map(([role, people]) => `${role}: ${people.join(", ")}`)
                .join(" · ");
              return (
                <li key={i}>
                  <span className="ta-data ta-secondary">{t.position}</span>
                  <span>
                    {t.title ?? "Untitled"}
                    {t.artists.length > 0 && (
                      <span className="ta-secondary"> · {names(t.artists)}</span>
                    )}
                    {own && <span className="ta-secondary ta-discogs__own">{own}</span>}
                  </span>
                  <span className="ta-data ta-secondary">{t.duration}</span>
                </li>
              );
            })}
          </ol>
        </section>
      )}
      {credits.length > 0 && (
        <section className="ta-details__section">
          <Heading className="ta-label">Credits on this edition</Heading>
          <dl>
            {credits.map(([role, people]) => (
              <div className="ta-details__row" key={role}>
                <dt>{role}</dt>
                <dd>{people.join(", ")}</dd>
              </div>
            ))}
          </dl>
        </section>
      )}
      <div className="ta-discogs__source">
        <DiscogsAttribution url={r.url} onOpen={onOpen} />
        <p className="ta-secondary">{DISCOGS_NOTICE}</p>
      </div>
    </div>
  );
}
