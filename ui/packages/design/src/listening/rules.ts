/**
 * Smart playlist rules, mirroring the `tonearm-listening` crate's JSON and messages, so
 * the editor can explain a problem before asking the server.
 */
export type RuleField =
  | "artist"
  | "albumArtist"
  | "album"
  | "title"
  | "tag"
  | "genre"
  | "composer"
  | "year"
  | "codec"
  | "sampleRate"
  | "bitDepth"
  | "lossless"
  | "favourite"
  | "playCount"
  | "lastPlayed"
  | "skips"
  | "dateAdded";

export type RuleOp =
  | "is"
  | "isNot"
  | "contains"
  | "notContains"
  | "before"
  | "after"
  | "between"
  | "atLeast"
  | "atMost"
  | "inTheLast"
  | "notInTheLast";

export interface Ago {
  amount: number;
  unit: "days" | "weeks" | "months";
}

export type RuleValue = string | number | boolean | [number, number] | Ago;

export interface Rule {
  field: RuleField;
  op: RuleOp;
  value: RuleValue;
}

export type RuleSort =
  | "random"
  | "mostPlayed"
  | "leastPlayed"
  | "recentlyPlayed"
  | "recentlyAdded"
  | "title"
  | "artist"
  | "album"
  | "year";

export interface SmartRules {
  match: "all" | "any";
  rules: Rule[];
  sort: RuleSort;
  limit: number | null;
}

/** What a set of rules matches, from the server's preview. */
export interface MatchCount {
  trackCount: number;
  durationMs: number;
}

export type ValueKind = "text" | "year" | "years" | "choice" | "bool" | "count" | "ago";

export const MAX_RULES = 20;

const TEXT: RuleField[] = ["artist", "albumArtist", "album", "title", "genre", "composer"];

export const RULE_FIELDS: { value: RuleField; label: string }[] = [
  { value: "artist", label: "Artist" },
  { value: "albumArtist", label: "Album artist" },
  { value: "album", label: "Album" },
  { value: "title", label: "Title" },
  { value: "tag", label: "Tag" },
  { value: "genre", label: "Genre" },
  { value: "composer", label: "Composer" },
  { value: "year", label: "Year" },
  { value: "codec", label: "Codec" },
  { value: "sampleRate", label: "Sample rate" },
  { value: "bitDepth", label: "Bit depth" },
  { value: "lossless", label: "Lossless" },
  { value: "favourite", label: "Favourite" },
  { value: "playCount", label: "Play count" },
  { value: "lastPlayed", label: "Last played" },
  { value: "skips", label: "Skips" },
  { value: "dateAdded", label: "Date added" },
];

const OP_LABEL: Record<RuleOp, string> = {
  is: "is",
  isNot: "is not",
  contains: "contains",
  notContains: "doesn't contain",
  before: "before",
  after: "after",
  between: "between",
  atLeast: "at least",
  atMost: "at most",
  inTheLast: "in the last",
  notInTheLast: "not in the last",
};

export const RULE_SORTS: { value: RuleSort; label: string }[] = [
  { value: "random", label: "Random" },
  { value: "mostPlayed", label: "Most played" },
  { value: "leastPlayed", label: "Least played" },
  { value: "recentlyPlayed", label: "Recently played" },
  { value: "recentlyAdded", label: "Recently added" },
  { value: "title", label: "Title" },
  { value: "artist", label: "Artist" },
  { value: "album", label: "Album" },
  { value: "year", label: "Year" },
];

export function opsFor(field: RuleField): { value: RuleOp; label: string }[] {
  const ops: RuleOp[] = TEXT.includes(field)
    ? ["contains", "notContains", "is", "isNot"]
    : field === "year"
      ? ["is", "isNot", "before", "after", "between"]
      : field === "codec" || field === "tag"
        ? ["is", "isNot"]
        : field === "sampleRate" || field === "bitDepth" || field === "playCount"
          ? ["is", "atLeast", "atMost"]
          : field === "skips"
            ? ["atLeast", "atMost"]
            : field === "lastPlayed" || field === "dateAdded"
              ? ["inTheLast", "notInTheLast"]
              : ["is"];
  return ops.map((value) => ({ value, label: OP_LABEL[value] }));
}

export function valueKind(field: RuleField, op: RuleOp): ValueKind {
  if (TEXT.includes(field)) return "text";
  if (field === "year") return op === "between" ? "years" : "year";
  if (field === "tag" || field === "codec" || field === "sampleRate" || field === "bitDepth")
    return "choice";
  if (field === "lossless" || field === "favourite") return "bool";
  if (field === "playCount" || field === "skips") return "count";
  return "ago";
}

function defaultValue(field: RuleField, op: RuleOp): RuleValue {
  switch (valueKind(field, op)) {
    case "text":
      return "";
    case "year":
      return 2000;
    case "years":
      return [1990, 1999];
    case "choice":
      if (field === "tag") return "";
      return field === "codec" ? "flac" : field === "bitDepth" ? 24 : 96_000;
    case "bool":
      return true;
    case "count":
      return field === "skips" ? 3 : 5;
    case "ago":
      return { amount: 30, unit: "days" };
  }
}

export const defaultRule = (): Rule => ({ field: "title", op: "contains", value: "" });

export const emptyRules = (): SmartRules => ({
  match: "all",
  rules: [defaultRule()],
  sort: "random",
  limit: null,
});

export function changeField(rule: Rule, field: RuleField): Rule {
  if (field === rule.field) return rule;
  const op = opsFor(field)[0]?.value ?? "is";
  return { field, op, value: defaultValue(field, op) };
}

export function changeOp(rule: Rule, op: RuleOp): Rule {
  const before = valueKind(rule.field, rule.op);
  const after = valueKind(rule.field, op);
  if (before === after) return { ...rule, op };
  if (before === "year" && after === "years" && typeof rule.value === "number")
    return { ...rule, op, value: [rule.value, rule.value] };
  if (before === "years" && after === "year" && Array.isArray(rule.value))
    return { ...rule, op, value: rule.value[0] };
  return { ...rule, op, value: defaultValue(rule.field, op) };
}

const isInt = (v: unknown, min: number, max: number): v is number =>
  typeof v === "number" && Number.isInteger(v) && v >= min && v <= max;

const YEAR = "Enter a year between 1000 and 2999.";

/** The server's message for a rule that can't be saved, or null. */
export function ruleError(rule: Rule): string | null {
  const v = rule.value;
  switch (valueKind(rule.field, rule.op)) {
    case "text":
      return typeof v === "string" && v.trim() && v.trim().length <= 200
        ? null
        : "Enter some text to match.";
    case "year":
      return isInt(v, 1000, 2999) ? null : YEAR;
    case "years":
      return Array.isArray(v) && isInt(v[0], 1000, 2999) && isInt(v[1], 1000, 2999) ? null : YEAR;
    case "choice":
      if (rule.field === "tag")
        return typeof v === "string" && /^[a-f0-9]{32}$/i.test(v) ? null : "Choose a tag.";
      if (rule.field === "codec")
        return typeof v === "string" && v.trim() ? null : "Choose a codec.";
      if (rule.field === "bitDepth")
        return v === 16 || v === 24 || v === 32 ? null : "Choose a bit depth.";
      return isInt(v, 1, 1_000_000) ? null : "Choose a sample rate.";
    case "bool":
      return typeof v === "boolean" ? null : "Choose Yes or No.";
    case "count":
      return isInt(v, 0, 100_000) ? null : "Enter a number between 0 and 100,000.";
    case "ago": {
      const a = v as Partial<Ago>;
      return typeof v === "object" &&
        !Array.isArray(v) &&
        isInt(a.amount, 1, 1000) &&
        ["days", "weeks", "months"].includes(a.unit ?? "")
        ? null
        : "Enter a number of days, weeks or months.";
    }
  }
}

/** Problems with the rule set as a whole, or null. Per-rule messages come from `ruleError`. */
export function rulesError(r: SmartRules): string | null {
  if (!r.rules.length) return "Add at least one rule.";
  if (r.rules.length > MAX_RULES) return "A smart playlist can have at most 20 rules.";
  if (r.limit !== null && !isInt(r.limit, 1, 10_000))
    return "Enter a limit between 1 and 10,000 tracks.";
  return null;
}

export const trackCount = (n: number) => (n === 1 ? "1 track" : `${n.toLocaleString("en")} tracks`);

/** "15 h 2 min", or "42 min" under an hour. */
export function listeningLength(ms: number): string {
  const minutes = Math.round(ms / 60_000);
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return h > 0 ? `${h} h ${m} min` : `${m} min`;
}
