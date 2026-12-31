/** What happens after a card's Play: the server started a room, or this app plays the result. */
import type { Track } from "./bridge";
import { cast, type Target } from "./castBridge";
import type { CardOutput, CardPreview, CardResult } from "./musicCards";
import type { Station } from "./radio";
import type { RoomTarget } from "./roomApi";
import { outcome, sameScene, sceneStore } from "./sceneStore";
import { scenes } from "./scenes";

/** The most tracks one request returns. */
const BATCH = 200;

export interface CardPlayer {
  /** The output this app controls now; null while it plays here. */
  target: Target | null;
  /** An active physical scan is valid only on its original route. */
  current?: (() => boolean) | undefined;
  /** Follows an output that's already playing. */
  attach: (target: Target) => Promise<void>;
  /** Back to playing on this device. */
  playHere: () => Promise<void>;
  playTracks: (tracks: Track[]) => void;
  startRadio: (station: Station) => void;
}

const isOn = (target: Target | null, output: RoomTarget) =>
  output.type === "connect"
    ? target?.kind === "connect" && target.id === output.player
    : target?.kind === "shared" && target.id === output.device;

async function targetOf(output: RoomTarget, name: string): Promise<Target> {
  if (output.type === "connect")
    return { kind: "connect", id: output.player, device: { id: output.player, name } };
  const saved = (await cast.saved()).find((r) => r.id === output.device);
  if (!saved) throw new Error(`${name} is no longer listed.`);
  return { kind: "shared", id: saved.id, device: saved.device };
}

/** In the card's order. Tracks that have gone since are left out. */
export async function loadTracks(ids: readonly number[]): Promise<Track[]> {
  const tracks: Track[] = [];
  for (let i = 0; i < ids.length; i += BATCH)
    tracks.push(...(await cast.tracks(ids.slice(i, i + BATCH))));
  return tracks;
}

/** Runs the matching synced scene here, with the same checks as its Run button. */
async function runScene(result: Extract<CardResult, { type: "scene" }>, player: CardPlayer) {
  await sceneStore.refresh();
  const { view } = sceneStore.get();
  const scene = view?.scenes.find((s) => s.id === result.id);
  if (!view || view.conflict || !scene || !sameScene(scene, result.definition))
    throw new Error(
      "This device has a different version of the scene. Sync your scenes in Settings, then try again.",
    );
  // "Wherever music plays now" means here once this device is chosen.
  if (player.current && scene.target !== "current" && (player.target || scene.target !== "local"))
    throw new Error("Choose where to run this scene.");
  if (!player.current && player.target && scene.target === "current") await player.playHere();
  const check = await scenes.preview(scene);
  if (!check.ready)
    throw new Error(check.issues.map((i) => i.message).join(" ") || "The scene can't run now.");
  if (player.current && !player.current()) return "";
  const { warnings } = await sceneStore.run(view, scene.id);
  return outcome(`${scene.name} is on.`, warnings);
}

/** Returns what to tell the user. */
export async function finishCard(
  result: CardResult,
  card: CardPreview,
  output: CardOutput | null,
  player: CardPlayer,
): Promise<string> {
  if (player.current && !player.current()) return "";
  if (
    player.current &&
    player.target &&
    player.target.kind !== "direct" &&
    (result.type !== "started" || !isOn(player.target, result.output))
  )
    throw new Error("The selected player changed. Choose where to play this card.");
  switch (result.type) {
    case "started": {
      const name = output?.name ?? player.target?.device.name ?? "the room";
      // A scene can leave a receiver without a queue, and following an empty one would fill it.
      if (card.info.kind === "scene") return `${card.label} is on in ${name}`;
      if (!isOn(player.target, result.output)) {
        try {
          await player.attach(await targetOf(result.output, name));
        } catch {
          return `Playing ${card.label} on ${name}. Open it under Output to control it.`;
        }
      }
      return `Playing ${card.label} on ${name}`;
    }
    case "tracks": {
      const tracks = await loadTracks(result.ids);
      if (!tracks.length) throw new Error("None of this card's music is available.");
      if (player.current && !player.current()) return "";
      if (!player.current && player.target) await player.playHere();
      player.playTracks(tracks);
      const gone = result.ids.length - tracks.length;
      return gone > 0
        ? `Playing ${card.label}. Left out ${gone.toLocaleString()} unavailable ${gone === 1 ? "track" : "tracks"}.`
        : `Playing ${card.label}`;
    }
    case "radio":
      if (!player.current && player.target) await player.playHere();
      player.startRadio(result.station);
      return `Playing ${card.label}`;
    case "scene":
      return runScene(result, player);
  }
}
