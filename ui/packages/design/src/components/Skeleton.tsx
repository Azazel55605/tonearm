/** Placeholders in the shape of what is loading, so the page doesn't jump when it arrives. */

interface SkeletonProps {
  /** Said by screen readers, e.g. "Loading albums…". */
  label: string;
  count?: number;
}

const places = (count: number) => Array.from({ length: count }, (_, i) => i);

export function AlbumGridSkeleton({ label, count = 12 }: SkeletonProps) {
  return (
    <div className="ta-skeletons" role="status">
      <span className="ta-visually-hidden">{label}</span>
      <div className="ta-album-grid" aria-hidden="true">
        {places(count).map((i) => (
          <div key={i} className="ta-album-card">
            <span className="ta-skeleton ta-skeleton--cover" />
            <span className="ta-skeleton ta-skeleton--line" />
            <span className="ta-skeleton ta-skeleton--line" data-short="" />
          </div>
        ))}
      </div>
    </div>
  );
}

export function TrackListSkeleton({ label, count = 8 }: SkeletonProps) {
  return (
    <div className="ta-skeletons" role="status">
      <span className="ta-visually-hidden">{label}</span>
      <div aria-hidden="true">
        {places(count).map((i) => (
          <div key={i} className="ta-skeleton-row">
            <span className="ta-skeleton ta-skeleton--square" />
            <span>
              <span className="ta-skeleton ta-skeleton--line" />
              <span className="ta-skeleton ta-skeleton--line" data-short="" />
            </span>
          </div>
        ))}
      </div>
    </div>
  );
}
