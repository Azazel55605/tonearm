import { useEffect, useState } from "react";
import { Button, Glass, SelectField, listeningLength } from "@tonearm/design";
import { server } from "./bridge";
import { Head, Problem } from "./screens";

type Entry = { name: string; artist: string; plays: number };
type Recap =
  | { year: null; years: [] }
  | {
      year: number;
      years: number[];
      plays: number;
      listenedMs: number;
      days: number;
      months: number[];
      artists: Entry[];
      tracks: Entry[];
      albums: Entry[];
    };

const months = [
  "January",
  "February",
  "March",
  "April",
  "May",
  "June",
  "July",
  "August",
  "September",
  "October",
  "November",
  "December",
];
const categories = [
  ["artists", "Top artists"],
  ["tracks", "Top tracks"],
  ["albums", "Top albums"],
] as const;

/** Stats → Annual recap: a screen of its own, so Back returns to Stats. */
export function RecapScreen() {
  return (
    <>
      <Head label="Stats" title="Annual recap" />
      <AnnualRecap />
    </>
  );
}

/** Server-owned, never written into the offline library or browser storage. */
export function AnnualRecap() {
  const [query, setQuery] = useState<{ year?: number }>({});
  const [tries, setTries] = useState(0);
  const [data, setData] = useState<Recap>();
  const [failed, setFailed] = useState(false);
  const [month, setMonth] = useState<number>();
  useEffect(() => {
    let live = true;
    let last = 0;
    const load = () => {
      const request = ++last;
      const path = query.year ? `recap?year=${query.year}` : "recap";
      void server.get<Recap>(path).then(
        (reply) => {
          if (live && request === last) {
            setData(reply);
            setFailed(false);
          }
        },
        () => {
          if (live && request === last) setFailed(true);
        },
      );
    };
    load();
    window.addEventListener("focus", load);
    return () => {
      live = false;
      window.removeEventListener("focus", load);
    };
  }, [query, tries]);
  if (failed)
    return (
      <>
        <Problem message="Couldn’t load your recap." />
        <Button
          onClick={() => {
            setFailed(false);
            setTries((n) => n + 1);
          }}
        >
          Try again
        </Button>
      </>
    );
  if (!data || (query.year && data.year !== null && data.year !== query.year))
    return <p role="status">Loading your year…</p>;
  if (data.year === null || !data.years.length)
    return (
      <p className="ta-secondary">
        Your recap will appear when you have recorded plays on this server.
      </p>
    );
  if (!data.plays)
    return (
      <p>
        No recorded plays in {data.year}.{" "}
        <Button size="sm" onClick={() => setQuery({})}>
          Show {Math.max(...data.years)}
        </Button>
      </p>
    );
  const max = Math.max(1, ...data.months);
  const busiest = months[data.months.indexOf(max)];
  return (
    <article className="app-recap">
      <Glass className="app-recap__summary">
        <header>
          <div>
            <p className="ta-label">Your year in music</p>
            <h2 className="ta-display">{data.year}</h2>
          </div>
          {data.years.length > 1 && (
            <SelectField
              label="Year"
              value={String(data.year)}
              options={data.years.map((y) => ({ value: String(y), label: String(y) }))}
              onChange={(e) => {
                setMonth(undefined);
                setQuery({ year: Number(e.target.value) });
              }}
            />
          )}
        </header>
        <dl className="app-you__totals">
          <div>
            <dt className="ta-label">Listening time</dt>
            <dd className="ta-headline">{listeningLength(data.listenedMs)}</dd>
          </div>
          <div>
            <dt className="ta-label">Plays</dt>
            <dd className="ta-headline">{data.plays.toLocaleString("en")}</dd>
          </div>
          <div>
            <dt className="ta-label">Days listened</dt>
            <dd className="ta-headline">{data.days}</dd>
          </div>
        </dl>
        <ol aria-label="Monthly listening time" className="app-recap__months">
          {data.months.map((ms, i) => {
            const label = `${months[i]} · ${listeningLength(ms)}`;
            return (
              <li key={i}>
                <button
                  type="button"
                  aria-label={label}
                  title={label}
                  aria-pressed={month === i}
                  onClick={() => setMonth(month === i ? undefined : i)}
                >
                  <span
                    data-busiest={ms === max || undefined}
                    data-selected={i === month || undefined}
                    style={{ height: `${(100 * ms) / max}%` }}
                  />
                  <small>
                    {months[i]?.slice(0, 1)}
                    <span>{months[i]?.slice(1, 3)}</span>
                  </small>
                </button>
              </li>
            );
          })}
        </ol>
        <p aria-live="polite">
          {month !== undefined
            ? `${months[month]} · ${listeningLength(data.months[month] ?? 0)}`
            : busiest
              ? `You listened most in ${busiest}, with ${listeningLength(max)}.`
              : null}
        </p>
      </Glass>
      <div className="app-you__tops">
        {categories.map(([key, title]) => (
          <section key={key} aria-label={title}>
            <h2 className="ta-title">{title}</h2>
            <ol className="app-recap__ranking">
              {data[key].map((item, i) => (
                <li key={i}>
                  <span className="ta-data ta-secondary">{i + 1}</span>
                  <div>
                    <p>{item.name}</p>
                    {key !== "artists" && <p className="ta-secondary">{item.artist}</p>}
                  </div>
                  <span className="ta-data" aria-label={`${item.plays} plays`}>
                    {item.plays.toLocaleString("en")}
                  </span>
                </li>
              ))}
            </ol>
          </section>
        ))}
      </div>
      <p className="ta-secondary">
        Private to your account. Based on recorded plays on this server, by calendar year in UTC.
      </p>
    </article>
  );
}
