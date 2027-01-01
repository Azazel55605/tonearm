import { useEffect, useState, type CSSProperties, type PointerEvent } from "react";
import { listeningLength } from "../listening/rules";
import { useReducedMotion } from "../motion";

export interface ListeningBar {
  key: string;
  /** Under the bar; left out where there isn't room for every one. */
  label?: string | undefined;
  /** Names the bar on its own, e.g. "Friday 3 January". */
  name: string;
  ms: number;
}

/** Counts up to `value` once, when it first appears; later changes show at once. */
export function CountUp({ value, format }: { value: number; format: (value: number) => string }) {
  const reduced = useReducedMotion();
  const [shown, setShown] = useState(reduced ? 1 : 0);
  useEffect(() => {
    if (reduced || typeof requestAnimationFrame !== "function") return;
    let frame = 0;
    let start: number | null = null;
    const step = (now: number) => {
      start ??= now;
      const t = Math.min(1, (now - start) / 700);
      setShown(1 - (1 - t) ** 3);
      if (t < 1) frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [reduced]);
  return (
    <>
      <span className="ta-visually-hidden">{format(value)}</span>
      <span aria-hidden="true">{format(reduced ? value : Math.round(value * shown))}</span>
    </>
  );
}

const pointed = (e: PointerEvent<HTMLElement>) => {
  const cell = e.target instanceof Element ? e.target.closest("[data-at]") : null;
  return cell ? Number(cell.getAttribute("data-at")) : null;
};

/** Listening over a period, one bar per day or month. Pointing at a bar reads it out above. */
export function ListeningBars({ title, bars }: { title: string; bars: ListeningBar[] }) {
  const [at, setAt] = useState<number | null>(null);
  const most = bars.reduce((best, b, i) => (b.ms > (bars[best]?.ms ?? 0) ? i : best), 0);
  const top = bars[most]?.ms ?? 0;
  const shown = at === null ? undefined : bars[at];
  const readout = shown
    ? `${shown.name}: ${shown.ms ? listeningLength(shown.ms) : "nothing"}`
    : top
      ? `Most on ${bars[most]?.name}: ${listeningLength(top)}`
      : "Nothing yet";
  return (
    <figure className="ta-listening">
      <figcaption>
        <h2 className="ta-title">{title}</h2>
        <p className="ta-secondary">{readout}</p>
      </figcaption>
      <div
        className="ta-listening__bars"
        aria-hidden="true"
        onPointerMove={(e) => setAt(pointed(e))}
        onPointerDown={(e) => setAt(pointed(e))}
        onPointerLeave={() => setAt(null)}
      >
        {bars.map((b, i) => (
          <span key={b.key} data-at={i} data-on={at === i || undefined}>
            <span
              className="ta-listening__bar"
              data-empty={!b.ms || undefined}
              style={{ "--_h": top ? b.ms / top : 0 } as CSSProperties}
            />
            <span className="ta-listening__tick ta-data">{b.label}</span>
          </span>
        ))}
      </div>
      <table className="ta-visually-hidden">
        <caption>{title}</caption>
        <tbody>
          {bars.map((b) => (
            <tr key={b.key}>
              <th scope="row">{b.name}</th>
              <td>{b.ms ? listeningLength(b.ms) : "Nothing"}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </figure>
  );
}

const DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const clock = (hour: number) => `${String(hour % 24).padStart(2, "0")}:00`;
/** Five steps are as many as the eye keeps apart in one hue. */
const STEPS = 5;

/** When in the week music plays: a row per day, Monday first, and a column per hour. */
export function ListeningHours({ title, week }: { title: string; week: number[][] }) {
  const [at, setAt] = useState<number | null>(null);
  const cells = week.flat();
  const top = Math.max(0, ...cells);
  const most = cells.indexOf(top);
  const say = (i: number) =>
    `${DAYS[Math.floor(i / 24)]}, ${clock(i % 24)} to ${clock((i % 24) + 1)}`;
  const level = (ms: number) => (ms && top ? Math.max(1, Math.ceil((ms / top) * STEPS)) : 0);
  const readout =
    at !== null
      ? `${say(at)}: ${cells[at] ? listeningLength(cells[at]) : "nothing"}`
      : top
        ? `Most on ${say(most)}: ${listeningLength(top)}`
        : "Nothing yet";
  return (
    <figure className="ta-listening">
      <figcaption>
        <h2 className="ta-title">{title}</h2>
        <p className="ta-secondary">{readout}</p>
      </figcaption>
      <div
        className="ta-listening__week"
        aria-hidden="true"
        onPointerMove={(e) => setAt(pointed(e))}
        onPointerDown={(e) => setAt(pointed(e))}
        onPointerLeave={() => setAt(null)}
      >
        {week.map((hours, day) => (
          <div key={DAYS[day]} className="ta-listening__row">
            <span className="ta-listening__tick ta-data">{DAYS[day]?.slice(0, 2)}</span>
            {hours.map((ms, hour) => (
              <span
                key={hour}
                className="ta-listening__cell"
                data-at={day * 24 + hour}
                data-on={at === day * 24 + hour || undefined}
                data-level={level(ms)}
              />
            ))}
          </div>
        ))}
        <div className="ta-listening__row">
          <span />
          {[0, 6, 12, 18].map((hour) => (
            <span key={hour} className="ta-listening__tick ta-data" data-hour="">
              {clock(hour)}
            </span>
          ))}
        </div>
      </div>
      <table className="ta-visually-hidden">
        <caption>{title}</caption>
        <tbody>
          {week.map((hours, day) => {
            const sum = hours.reduce((a, b) => a + b, 0);
            const peak = hours.indexOf(Math.max(...hours));
            return (
              <tr key={DAYS[day]}>
                <th scope="row">{DAYS[day]}</th>
                <td>{sum ? `${listeningLength(sum)}, most at ${clock(peak)}` : "Nothing"}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </figure>
  );
}
