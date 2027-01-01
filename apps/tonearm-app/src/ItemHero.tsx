/** The top of an album's or artist's page: its picture in its own light, and a slim bar once it has
 * scrolled away. */
import { useEffect, useRef, useState, type ReactNode } from "react";
import { ArrowLeft, Play } from "lucide-react";
import { artLightStyle, Button, generatedCover, IconButton, useArtPalette } from "@tonearm/design";

export function ItemHero({
  label,
  title,
  art,
  colours,
  seed,
  round = false,
  playLabel,
  onPlay,
  onBack,
  children,
}: {
  label: string;
  title: string;
  /** The picture, filling its box. */
  art: ReactNode;
  /** The cover that lends its colours; a small copy is enough. */
  colours: string | undefined;
  /** For the generated cover when there is none. */
  seed: string;
  round?: boolean;
  /** E.g. "Play album". */
  playLabel: string;
  /** Left out while there is nothing to play. */
  onPlay?: (() => void) | undefined;
  onBack: () => void;
  /** What is known about it, then its buttons in a `div`. */
  children: ReactNode;
}) {
  const palette = useArtPalette(colours, undefined, generatedCover(seed));
  const header = useRef<HTMLElement>(null);
  const [away, setAway] = useState(false);
  useEffect(() => {
    const el = header.current;
    if (!el || typeof IntersectionObserver === "undefined") return;
    const watch = new IntersectionObserver(
      // Out of view above the page, not because the page itself is hidden.
      ([entry]) =>
        setAway(
          !!entry?.rootBounds?.height &&
            !entry.isIntersecting &&
            entry.boundingClientRect.top < entry.rootBounds.top,
        ),
      { root: el.closest(".app-scroll") },
    );
    watch.observe(el);
    return () => watch.disconnect();
  }, []);
  return (
    <>
      <div className="app-slim" data-shown={away || undefined} inert={!away} aria-hidden={!away}>
        <div className="app-slim__bar ta-art ta-art-light" style={artLightStyle(palette)}>
          <IconButton label="Back" icon={<ArrowLeft size={18} />} onClick={onBack} />
          <span className="app-slim__art" data-round={round || undefined}>
            {art}
          </span>
          <span className="app-slim__title">{title}</span>
          {onPlay && (
            <IconButton
              variant="primary"
              label={playLabel}
              icon={<Play size={18} fill="currentColor" />}
              onClick={onPlay}
            />
          )}
        </div>
      </div>
      <div className="app-hero">
        <div
          className="app-hero__wash ta-art ta-art-light"
          style={artLightStyle(palette)}
          aria-hidden="true"
        />
        <Button
          variant="ghost"
          icon={<ArrowLeft size={16} />}
          onClick={onBack}
          className="app-back"
        >
          Back
        </Button>
        <header className="app-album" ref={header}>
          <span className="app-album__art" data-round={round || undefined}>
            {art}
          </span>
          <div className="app-album__text">
            <span className="ta-label">{label}</span>
            <h1 className="ta-headline">{title}</h1>
            {children}
          </div>
        </header>
      </div>
    </>
  );
}
