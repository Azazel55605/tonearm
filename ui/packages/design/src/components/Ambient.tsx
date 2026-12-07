export interface AmbientBackdropProps {
  /** Artwork URL whose colours light the interface. */
  src?: string | undefined;
  /** Fill the nearest positioned ancestor instead of the viewport (previews, embedded frames). */
  contained?: boolean;
}

/**
 * The album-art light behind all glass. Mount once per app, at the root.
 * Brightness is capped by the `ambient.opacity` token, which the contrast
 * check uses as its worst case.
 */
export function AmbientBackdrop({ src, contained = false }: AmbientBackdropProps) {
  return (
    <div className="ta-ambient" data-contained={contained || undefined} aria-hidden="true">
      {src && <div className="ta-ambient__light" style={{ backgroundImage: `url("${src}")` }} />}
    </div>
  );
}
