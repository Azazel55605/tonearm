/** Album light behind every page: of the cover the remote rests on, the page's own, or what plays. */
import { useEffect, useState } from "react";
import { artLightStyle, paletteFromImage, type ArtPalette } from "@tonearm/design";

/** Passing over covers leaves the light alone; resting on one changes it. */
const REST_MS = 450;

const coverIn = (el: Element | null | undefined) =>
  el?.querySelector<HTMLImageElement>("img.ta-artwork__image")?.currentSrc || undefined;

export function TvBackdrop({ playing, page }: { playing: string | undefined; page: unknown }) {
  const [focused, setFocused] = useState<string>();
  const [layers, setLayers] = useState<{ key: string; palette: ArtPalette }[]>([]);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const look = () => {
      const own = document.activeElement?.closest(".tv-main") ? document.activeElement : null;
      setFocused(
        coverIn(own) ?? coverIn(document.querySelector(".tv-collection__art")?.parentElement),
      );
    };
    const later = () => {
      clearTimeout(timer);
      timer = setTimeout(look, REST_MS);
    };
    later();
    document.addEventListener("focusin", later);
    return () => {
      clearTimeout(timer);
      document.removeEventListener("focusin", later);
    };
  }, [page]);
  const cover = focused ?? playing;
  useEffect(() => {
    if (!cover) return;
    let live = true;
    void paletteFromImage(cover).then(
      (palette) => {
        if (!live || !palette) return;
        // The one before stays underneath while this one fades in.
        setLayers((now) =>
          now.at(-1)?.key === cover ? now : [...now.slice(-1), { key: cover, palette }],
        );
      },
      () => {
        // A cover that can't be read leaves the light as it was.
      },
    );
    return () => {
      live = false;
    };
  }, [cover]);
  return (
    <div className="tv-light" aria-hidden="true">
      {layers.map((layer) => (
        <span
          key={layer.key}
          className="ta-art ta-art-light"
          style={artLightStyle(layer.palette)}
        />
      ))}
    </div>
  );
}
