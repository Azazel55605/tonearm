import { useState } from "react";
import { Speaker } from "lucide-react";
import { ambient, errorText, type AmbientPreset } from "../bridge";
import { CATEGORIES, DEFAULT_MINUTES, mixOf, soundsOf } from "../ambientMix";
import { ambientCover } from "../ambientArt";
import { useTv } from "./context";
import { tvId } from "./nav";
import { TvError, TvRow, TvTile, useTvLoad } from "./parts";
import { tvPlayer } from "./player";

const surroundKey = "tonearm.tv.surroundScenes";

/** Soundscapes, saved mixes and single sounds. The TV plays them itself, even when the
 * active library is on a server. */
export function TvSoundscapes() {
  const { say, push } = useTv();
  const { data, error } = useTvLoad(ambient.get, "scenes");
  const [surround, setSurround] = useState(() => localStorage.getItem(surroundKey) !== "0");
  if (error) return <TvError message={error} />;
  if (!data) return null;
  const scenes = [...(data.soundscapes ?? []), ...data.saved];
  const sounds = soundsOf(data);
  if (!scenes.length && !sounds.length) {
    return <p className="tv-empty">No ambient sounds on this device.</p>;
  }
  const play = async ({ name, mix }: AmbientPreset, stereo = false) => {
    const layout = surround && !stereo ? (mix.settings?.scene?.layout ?? "auto") : "stereo";
    const track = await ambient.track({
      name,
      mix: { ...mix, settings: { ...mix.settings, scene: { ...mix.settings?.scene, layout } } },
    });
    await tvPlayer.play([track]);
    push({ name: "now" });
  };
  return (
    <>
      <TvRow title="Soundscapes" id="tv-ambient-soundscapes">
        <button
          type="button"
          id="tv-scenes-surround"
          className="tv-tile"
          aria-pressed={surround}
          data-tv-default={!scenes.length || undefined}
          onClick={() => {
            localStorage.setItem(surroundKey, surround ? "0" : "1");
            setSurround(!surround);
          }}
        >
          <span className="tv-tile__art tv-tile__art--icon">
            <Speaker aria-hidden="true" size={40} />
          </span>
          <span className="tv-tile__title">Auto surround</span>
          <span className="tv-tile__subtitle">{surround ? "Up to 7.1" : "Stereo"}</span>
        </button>
        {scenes.map((preset, i) => (
          <TvTile
            key={i}
            id={tvId("ambient-scene", i)}
            initial={i === 0}
            title={preset.name}
            subtitle={`${preset.mix.minutes ?? 60} min`}
            cover={ambientCover(preset.mix)}
            onSelect={() =>
              play(
                preset,
                i >= (data.soundscapes?.length ?? 0) && !preset.mix.settings?.scene?.layout,
              ).catch((e: unknown) => say(errorText(e)))
            }
          />
        ))}
      </TvRow>
      {CATEGORIES.map(([key, title]) => {
        const group = sounds.filter((s) => s.category === key);
        if (!group.length) return null;
        return (
          <TvRow key={key} title={title} id={"tv-ambient-" + key}>
            {group.map((s) => {
              const mix = mixOf(
                { [s.id]: s.level },
                DEFAULT_MINUTES,
                data.defaults,
                data.defaults,
                data.sounds,
              );
              return (
                <TvTile
                  key={s.id}
                  id={tvId("ambient-sound", s.id)}
                  title={s.name}
                  subtitle={s.headphones ? "Headphones" : DEFAULT_MINUTES + " min"}
                  cover={ambientCover(mix)}
                  onSelect={() =>
                    play({ name: s.name, mix }, s.headphones).catch((e: unknown) =>
                      say(errorText(e)),
                    )
                  }
                />
              );
            })}
          </TvRow>
        );
      })}
    </>
  );
}

export function TvAmbient() {
  return (
    <div className="tv-page tv-scroll">
      <h1 className="tv-page__title">Ambient sound</h1>
      <TvSoundscapes />
    </div>
  );
}
