import type { TrackCredit } from "../types/credits";

/** Role keys in the order credits are read, with their labels. */
const ROLES: Record<string, string> = {
  artist: "Artist",
  performer: "Performer",
  composer: "Composer",
  writer: "Writer",
  lyricist: "Lyricist",
  conductor: "Conductor",
  arranger: "Arranger",
  producer: "Producer",
  executiveProducer: "Executive producer",
  coProducer: "Co-producer",
  engineer: "Engineer",
  recordingEngineer: "Recording engineer",
  mixEngineer: "Mix engineer",
  masteringEngineer: "Mastering engineer",
  assistantEngineer: "Assistant engineer",
  remixer: "Remixer",
  dj: "DJ",
  director: "Director",
};
const ORDER = Object.keys(ROLES);

/** A label for any role, including ones added after this version. */
export function creditRole(role: string): string {
  const known = ROLES[role];
  if (known) return known;
  const words = role
    .replace(/([a-z\d])([A-Z])/g, "$1 $2")
    .replace(/[_-]+/g, " ")
    .trim()
    .toLowerCase();
  return words ? words.charAt(0).toUpperCase() + words.slice(1) : "Other";
}

export interface CreditGroup {
  role: string;
  people: { credit: TrackCredit; note: string }[];
}

/**
 * Credits by role, each person once per role with their instruments. `note` adds to a name, such
 * as the tracks someone is on; it gets every credit that person has in the role.
 */
export function groupCredits<T extends TrackCredit>(
  credits: T[],
  note?: (credits: T[]) => string | undefined,
): CreditGroup[] {
  const roles = new Map<string, Map<string, T[]>>();
  for (const c of credits) {
    const people = roles.get(c.role) ?? new Map<string, T[]>();
    roles.set(c.role, people);
    people.set(c.personId, [...(people.get(c.personId) ?? []), c]);
  }
  const rank = (role: string) => (ORDER.includes(role) ? ORDER.indexOf(role) : ORDER.length);
  return [...roles]
    .sort(([a], [b]) => rank(a) - rank(b))
    .map(([role, people]) => ({
      role,
      people: [...people.values()].flatMap((own) => {
        const [credit] = own;
        const details = new Set(own.flatMap((c) => (c.detail ? [c.detail] : [])));
        const extra = note?.(own);
        return credit ? [{ credit, note: [...details, ...(extra ? [extra] : [])].join(", ") }] : [];
      }),
    }));
}

/** Names by role. With `onPerson` each name opens that person. */
export function CreditList({
  groups,
  onPerson,
}: {
  groups: CreditGroup[];
  onPerson?: ((credit: TrackCredit) => void) | undefined;
}) {
  return (
    <dl className="ta-credits">
      {groups.map((g) => (
        <div className="ta-details__row" key={g.role}>
          <dt>{creditRole(g.role)}</dt>
          <dd>
            <ul role="list">
              {g.people.map(({ credit, note }) => (
                <li key={credit.personId}>
                  {onPerson ? (
                    <button
                      type="button"
                      className="ta-credits__person"
                      onClick={() => onPerson(credit)}
                    >
                      {credit.name}
                    </button>
                  ) : (
                    <span>{credit.name}</span>
                  )}
                  {note && <span className="ta-secondary"> {note}</span>}
                </li>
              ))}
            </ul>
          </dd>
        </div>
      ))}
    </dl>
  );
}
