/**
 * Weather outside: a soundscape made only from the weather, which the app keeps in step with
 * the forecast and the time of day while it plays. Opening the dialog sends nothing. Searching
 * and Play do, and both say so.
 */
import { useEffect, useRef, useState } from "react";
import { CloudSun, Play, RefreshCw, Search, Square } from "lucide-react";
import { Button, Dialog, Segmented, TextField, type PlaceHit } from "@tonearm/design";
import { errorText, type Track } from "./bridge";
import { weather, type LiveListening, type LiveWeather, type Sky } from "./ambientTimeline";
import { rememberPlain } from "./ambientPlain";
import { placeText, skyText } from "./AmbientWeather";
import { useOpenLink } from "./links";

/** A track lasts up to six hours. The same one again keeps a whole day going. */
const COPIES = 4;
const PART = { night: "Night", dawn: "Dawn", day: "Daytime", dusk: "Dusk" };
const LISTEN: { value: LiveListening; label: string }[] = [
  { value: "outside", label: "Outside" },
  { value: "window", label: "By the window" },
];

const time = (ms: number) =>
  new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
const degrees = (sky: Sky) => `${Math.round(sky.temperature) + 0} °C`;

/** What the app follows now; undefined until it answers. */
export function useLiveWeather(): LiveWeather | null | undefined {
  const [live, setLive] = useState<LiveWeather | null | undefined>();
  useEffect(() => {
    let here = true;
    let heard = false;
    const off = weather.live.onChange((next) => {
      heard = true;
      if (here) setLive(next);
    });
    weather.live.get().then(
      (now) => here && !heard && setLive(now?.sky ? now : null),
      () => here && setLive(null),
    );
    return () => {
      here = false;
      void off.then((stop) => stop());
    };
  }, []);
  return live;
}

const summary = (live: LiveWeather) =>
  [skyText(live.sky.code), degrees(live.sky), PART[live.part]].join(" · ");

/** When the sky changes next, as far as the forecast goes. */
export function nextChange(live: LiveWeather): string {
  const now = skyText(live.sky.code);
  const next = live.hours.find((h) => h.at > Date.now() && skyText(h.sky.code) !== now);
  return next
    ? `${skyText(next.sky.code)} from about ${time(next.at)}.`
    : `No change in the forecast for the next ${live.hours.length} hours.`;
}

export function LiveWeatherCard({
  current,
  castingTo,
  onPlay,
}: {
  current: Track | null;
  castingTo: string | null;
  onPlay: (tracks: Track[], start: number) => void;
}) {
  const live = useLiveWeather();
  const [open, setOpen] = useState(false);
  const playing = !!live && !castingTo && current?.id === live.id;
  return (
    <>
      <button
        type="button"
        className="app-live-weather"
        data-playing={playing || undefined}
        aria-haspopup="dialog"
        onClick={() => setOpen(true)}
      >
        <span className="app-live-weather__icon" aria-hidden="true">
          <CloudSun size={24} />
        </span>
        <span className="app-live-weather__text">
          <span className="app-live-weather__name">Weather outside</span>
          <span className="ta-secondary">
            {playing
              ? `Playing · ${summary(live)}`
              : "A soundscape that follows the weather and the time of day."}
          </span>
        </span>
      </button>
      {open && (
        <LiveWeatherDialog castingTo={castingTo} onPlay={onPlay} onClose={() => setOpen(false)} />
      )}
    </>
  );
}

function LiveWeatherDialog({
  castingTo,
  onPlay,
  onClose,
}: {
  castingTo: string | null;
  onPlay: (tracks: Track[], start: number) => void;
  onClose: () => void;
}) {
  const [from, setFrom] = useState<"device" | "town">("device");
  const [town, setTown] = useState<PlaceHit | null>(null);
  const [listening, setListening] = useState<LiveListening>("outside");
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<PlaceHit[] | null>(null);
  const [busy, setBusy] = useState<"search" | "play" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const open = useOpenLink();
  // Closing the dialog while it's asking means: don't play.
  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
    };
  }, []);
  const term = query.trim();
  const work = (kind: "search" | "play", job: () => Promise<void>) => {
    setBusy(kind);
    setError(null);
    job()
      .catch((e: unknown) => here.current && setError(errorText(e)))
      .finally(() => here.current && setBusy(null));
  };
  const search = () =>
    work("search", async () => {
      const { consent } = await weather.consent();
      if (!consent.enabled) await weather.consent({ ...consent, enabled: true });
      const places = await weather.places(term);
      if (here.current) setFound(places);
    });
  const play = () =>
    work("play", async () => {
      const place = from === "device" ? from : town;
      if (!place) return;
      const { track, plain } = await weather.live.start(place, listening);
      if (!here.current) {
        await weather.live.stop();
        return;
      }
      rememberPlain(track.id, plain);
      onPlay(Array<Track>(COPIES).fill(track), 0);
      onClose();
    });
  const link = (url: string, text: string) => (
    <button type="button" className="app-inline-link" onClick={() => open(url)}>
      {text}
    </button>
  );
  return (
    <Dialog
      open
      onClose={onClose}
      title="Weather outside"
      variant="sheet"
      swipeToClose
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            icon={<Play size={16} />}
            disabled={!!busy || !!castingTo || (from === "town" && !town)}
            onClick={play}
          >
            {busy === "play" ? "Checking the weather…" : "Play"}
          </Button>
        </>
      }
    >
      <div className="app-live-weather__form">
        <p className="ta-secondary">
          Rain, wind, thunder, snow, birds and crickets, as they’d sound where you are. It changes
          slowly with the forecast and the time of day, for up to a day.
        </p>
        <div className="app-live-weather__choice">
          <span className="ta-label" aria-hidden="true">
            Weather from
          </span>
          <Segmented
            label="Weather from"
            options={[
              { value: "device", label: "This device’s location" },
              { value: "town", label: "A town" },
            ]}
            value={from}
            onChange={setFrom}
          />
        </div>
        {from === "town" && (
          <>
            <form
              className="app-weather__search"
              onSubmit={(e) => {
                e.preventDefault();
                if (term.length >= 2) search();
              }}
            >
              <TextField
                label="Town or city"
                value={query}
                maxLength={100}
                autoComplete="off"
                onChange={(e) => setQuery(e.target.value)}
              />
              <Button
                type="submit"
                icon={<Search size={16} />}
                disabled={term.length < 2 || !!busy}
              >
                {busy === "search" ? "Searching…" : "Search"}
              </Button>
            </form>
            {found && (
              <ul className="app-weather__places" aria-label="Places">
                {found.map((p, i) => (
                  <li key={i}>
                    <Button
                      variant="ghost"
                      onClick={() => {
                        setTown(p);
                        setFound(null);
                        setQuery("");
                      }}
                    >
                      {placeText(p)}
                    </Button>
                  </li>
                ))}
                {!found.length && <li className="ta-secondary">No place with that name.</li>}
              </ul>
            )}
            {town && (
              <p>
                Weather from <strong>{placeText(town)}</strong>
              </p>
            )}
          </>
        )}
        <div className="app-live-weather__choice">
          <span className="ta-label" aria-hidden="true">
            Listen from
          </span>
          <Segmented
            label="Listen from"
            options={LISTEN}
            value={listening}
            onChange={setListening}
          />
        </div>
        {castingTo && (
          <p role="status">
            This plays only on this device for now. Move playback here from {castingTo} first.
          </p>
        )}
        <p className="ta-tertiary app-ambient__note">
          {from === "device"
            ? "Play allows Tonearm to read an approximate location once"
            : "Search sends the name you type to Open-Meteo. Play allows Tonearm to use the town"}
          {
            " and to send it, rounded to about 11 km, to Open-Meteo every 20 minutes while this plays."
          }
          {" The place isn’t saved, and Tonearm asks again after it restarts. Weather data by "}
          {link("https://open-meteo.com/", "Open-Meteo")}, places from{" "}
          {link("https://www.geonames.org/", "GeoNames")}.
        </p>
        {error && (
          <p className="app-error" role="alert">
            {error}
          </p>
        )}
      </div>
    </Dialog>
  );
}

/** In Now playing, in place of sliders that the next update would move anyway. */
export function LiveWeatherNow({ live }: { live: LiveWeather }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [listening, setListening] = useState(live.listening);
  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
    };
  }, []);
  // "Checking" ends with the answer, not with the request.
  const [asked, setAsked] = useState<LiveWeather | null>(null);
  const checking = busy || asked === live;
  const act = (job: () => Promise<unknown>) => {
    setError(null);
    job().catch((e: unknown) => here.current && setError(errorText(e)));
  };
  return (
    <div className="app-ambient-now">
      <h3 className="ta-title">{summary(live)}</h3>
      <p className="ta-secondary" role="status">
        {live.failed
          ? `The forecast isn’t available right now. This follows the one from ${time(live.checkedAt)}.`
          : `${nextChange(live)} Checked at ${time(live.checkedAt)}.`}
      </p>
      <ul className="app-live-weather__hours" aria-label="Next hours">
        {live.hours.slice(0, 6).map((h) => (
          <li key={h.at}>
            <span className="ta-data">{time(h.at)}</span>
            <span>{skyText(h.sky.code)}</span>
            <span className="ta-data">{degrees(h.sky)}</span>
          </li>
        ))}
      </ul>
      <div className="app-live-weather__choice">
        <span className="ta-label" aria-hidden="true">
          Listen from
        </span>
        <Segmented
          label="Listen from"
          options={LISTEN}
          value={listening}
          onChange={(next) => {
            setListening(next);
            act(() => weather.live.listenFrom(next));
          }}
        />
      </div>
      <div className="app-ambient__actions">
        <Button
          icon={<RefreshCw size={16} />}
          disabled={checking}
          onClick={() => {
            setBusy(true);
            act(() =>
              weather.live
                .refresh(live.device)
                .then(() => setAsked(live))
                .finally(() => setBusy(false)),
            );
          }}
        >
          {checking ? "Checking…" : "Check now"}
        </Button>
        <Button
          variant="ghost"
          icon={<Square size={16} />}
          onClick={() => act(() => weather.live.stop())}
        >
          Stop following
        </Button>
      </div>
      <p className="ta-tertiary app-ambient__note">
        {live.device && <>Been on the move? Check now reads your location again. </>}
        Changes fade in within a few minutes. Stop following keeps the sound as it is.
      </p>
      {error && (
        <p className="app-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
