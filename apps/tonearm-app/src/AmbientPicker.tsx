/**
 * The sound picker: search and category filters above a grid of every sound
 * the app can make. Adding a sound doesn't play anything.
 */
import { useLayoutEffect, useRef } from "react";
import { Plus, SlidersHorizontal } from "lucide-react";
import { Button, Segmented, TextField } from "@tonearm/design";
import type { AmbientCategory, AmbientMix } from "./bridge";
import { ambientCover } from "./ambientArt";
import { CATEGORIES, findSounds, layerName, type SoundEntry } from "./ambientMix";

export type CategoryFilter = AmbientCategory | "all";
const FILTERS = [
  { value: "all" as const, label: "All" },
  ...CATEGORIES.map(([value, label]) => ({ value, label })),
];
const categoryName = Object.fromEntries(CATEGORIES) as Record<AmbientCategory, string>;

/** A sound's own cover: drawn once and cached, and never animated here. */
export function soundCover(id: string): string {
  const mix: AmbientMix =
    id in layerName ? { [id]: 60 } : { settings: { layers: { [id]: { level: 60 } } } };
  return ambientCover(mix);
}

export function AmbientPicker({
  sounds,
  inMix,
  query,
  category,
  onQuery,
  onCategory,
  onAdd,
  onEdit,
  scroll,
}: {
  sounds: SoundEntry[];
  /** IDs already in the mix: they get Edit instead of Add. */
  inMix: ReadonlySet<string>;
  query: string;
  category: CategoryFilter;
  onQuery: (q: string) => void;
  onCategory: (c: CategoryFilter) => void;
  onAdd: (id: string) => void;
  onEdit: (id: string) => void;
  /** Where the list was scrolled to, kept while an editor is open in its place. */
  scroll: { current: number };
}) {
  const shown = findSounds(sounds, query, category);
  const list = useRef<HTMLDivElement>(null);
  // Back from a sound's settings returns to the same place in the list.
  useLayoutEffect(() => {
    const el = list.current;
    if (!el) return;
    el.scrollTop = scroll.current;
    return () => {
      scroll.current = el.scrollTop;
    };
  }, [scroll]);
  return (
    <div className="app-ambient-picker">
      <TextField
        label="Search sounds"
        hideLabel
        type="search"
        value={query}
        placeholder="Fireplace, rain, train…"
        onChange={(e) => onQuery(e.target.value)}
      />
      <Segmented label="Category" options={FILTERS} value={category} onChange={onCategory} />
      <div className="app-ambient-picker__list" ref={list}>
        {shown.length === 0 ? (
          <p className="ta-secondary" role="status">
            No sounds match “{query.trim()}”.
          </p>
        ) : (
          <ul className="app-ambient-picker__grid" aria-label="Sounds">
            {shown.map((s) => {
              const added = inMix.has(s.id);
              return (
                <li key={s.id} className="app-ambient-picker__sound">
                  <img src={soundCover(s.id)} alt="" loading="lazy" decoding="async" />
                  <span className="app-ambient-picker__name">
                    <span>{s.name}</span>
                    <span className="ta-tertiary">{categoryName[s.category]}</span>
                  </span>
                  {added ? (
                    <Button
                      size="sm"
                      variant="ghost"
                      icon={<SlidersHorizontal size={16} />}
                      aria-label={`Edit ${s.name}`}
                      onClick={() => onEdit(s.id)}
                    >
                      Edit
                    </Button>
                  ) : (
                    <Button
                      size="sm"
                      icon={<Plus size={16} />}
                      aria-label={`Add ${s.name}`}
                      onClick={() => onAdd(s.id)}
                    >
                      Add
                    </Button>
                  )}
                </li>
              );
            })}
          </ul>
        )}
      </div>
    </div>
  );
}
