import { createContext, useContext, useState, type ReactNode } from "react";
import { Dialog } from "@tonearm/design";
import { errorText, type Track } from "../bridge";
import type { TvNav } from "./nav";
import { tvPlayer, type TvPlayer } from "./player";

export interface TvContextValue extends TvNav {
  playback: TvPlayer | null;
  /** A short message at the bottom of the screen. */
  say: (message: string) => void;
}

const TvContext = createContext<TvContextValue | null>(null);
export const TvProvider = TvContext.Provider;

export function useTv() {
  const value = useContext(TvContext);
  if (!value) throw new Error("useTv outside the TV shell");
  return value;
}

interface Menu {
  title: string;
  tracks: Track[];
}

/**
 * Play next, add to queue and go to album or artist for one track or a short
 * selection. Long collections use their own native commands instead.
 */
export function useTrackMenu(): [ReactNode, (tracks: Track[], title: string) => void] {
  const tv = useTv();
  const [menu, setMenu] = useState<Menu | null>(null);
  const close = () => setMenu(null);
  const run = (action: () => Promise<unknown>, done: string) => {
    close();
    action().then(
      () => tv.say(done),
      (e: unknown) => tv.say(errorText(e)),
    );
  };
  const position = tv.playback?.current ? tv.playback.index + 1 : 0;
  const end = tv.playback?.total ?? 0;
  const first = menu?.tracks[0];
  const single = menu?.tracks.length === 1 ? first : undefined;
  // Downloads keep server IDs even when the TV is browsing device folders.
  const trackScope = single && single.id < 0 ? "device" : "server";
  const element = (
    <Dialog open={!!menu} onClose={close} title={menu?.title ?? ""} className="tv-menu">
      {menu && (
        <div className="tv-menu__actions">
          <button
            type="button"
            className="tv-menu__item"
            data-tv-default
            onClick={() => run(() => tvPlayer.insert(menu.tracks, position), "Playing next")}
          >
            Play next
          </button>
          <button
            type="button"
            className="tv-menu__item"
            onClick={() => run(() => tvPlayer.insert(menu.tracks, end), "Added to the queue")}
          >
            Add to queue
          </button>
          {single && !single.provider && trackScope === tv.scope && (
            <>
              <button
                type="button"
                className="tv-menu__item"
                onClick={() => {
                  close();
                  tv.push({
                    name: "collection",
                    collection: { kind: "album", id: single.album.id },
                    header: {
                      title: single.album.name,
                      subtitle: single.albumArtist.name,
                      artworkId: single.artworkId,
                    },
                  });
                }}
              >
                Go to album
              </button>
              <button
                type="button"
                className="tv-menu__item"
                onClick={() => {
                  close();
                  tv.push({
                    name: "collection",
                    collection: { kind: "artist", id: single.artist.id },
                    header: { title: single.artist.name, artworkId: single.artworkId },
                  });
                }}
              >
                Go to artist
              </button>
            </>
          )}
        </div>
      )}
    </Dialog>
  );
  return [element, (tracks, title) => setMenu({ tracks, title })];
}
