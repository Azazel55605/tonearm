import { Plus, X } from "lucide-react";
import { Button, IconButton } from "./Button";
import { SelectField, TextField } from "./Form";
import { Segmented } from "./Segmented";
import {
  MAX_RULES,
  RULE_FIELDS,
  RULE_SORTS,
  changeField,
  changeOp,
  defaultRule,
  listeningLength,
  opsFor,
  ruleError,
  rulesError,
  trackCount,
  valueKind,
  type Ago,
  type MatchCount,
  type Rule,
  type RuleField,
  type RuleOp,
  type RuleSort,
  type SmartRules,
} from "../listening/rules";

export interface SmartRuleEditorProps {
  name: string;
  onName: (name: string) => void;
  nameError?: string | null | undefined;
  rules: SmartRules;
  onRules: (rules: SmartRules) => void;
  /** Codecs and sample rates in this library, for the choice fields. */
  codecs: string[];
  sampleRates: number[];
  /** Your tags in this library, for the Tag field. */
  tags?: { id: string; name: string }[] | undefined;
  /** The live match line; null while it loads or the rules have a problem. */
  count: MatchCount | null;
}

const num = (s: string) => (s.trim() === "" ? Number.NaN : Number(s));

function ValueInput({
  rule,
  n,
  codecs,
  sampleRates,
  tags,
  onChange,
}: {
  rule: Rule;
  n: number;
  codecs: string[];
  sampleRates: number[];
  tags: { id: string; name: string }[];
  onChange: (r: Rule) => void;
}) {
  const label = `Value for rule ${n}`;
  const set = (value: Rule["value"]) => onChange({ ...rule, value });
  const v = rule.value;
  switch (valueKind(rule.field, rule.op)) {
    case "text":
      return (
        <TextField
          label={label}
          hideLabel
          value={typeof v === "string" ? v : ""}
          onChange={(e) => set(e.target.value)}
        />
      );
    case "year":
    case "count":
      return (
        <TextField
          label={label}
          hideLabel
          type="number"
          inputMode="numeric"
          value={typeof v === "number" && !Number.isNaN(v) ? String(v) : ""}
          onChange={(e) => set(num(e.target.value))}
        />
      );
    case "years": {
      const [a, b] = Array.isArray(v) ? v : [Number.NaN, Number.NaN];
      return (
        <span className="ta-smart-rule__pair">
          <TextField
            label={`From year, rule ${n}`}
            hideLabel
            type="number"
            inputMode="numeric"
            value={Number.isNaN(a) ? "" : String(a)}
            onChange={(e) => set([num(e.target.value), b])}
          />
          <span className="ta-secondary">and</span>
          <TextField
            label={`To year, rule ${n}`}
            hideLabel
            type="number"
            inputMode="numeric"
            value={Number.isNaN(b) ? "" : String(b)}
            onChange={(e) => set([a, num(e.target.value)])}
          />
        </span>
      );
    }
    case "choice": {
      if (rule.field === "tag") {
        const known = tags.some((t) => t.id === v);
        return (
          <SelectField
            label={label}
            hideLabel
            options={[
              // Until one is chosen, or while a saved rule's tag isn't in the list.
              ...(known
                ? []
                : [{ value: String(v), label: tags.length ? "Choose a tag" : "No tags yet" }]),
              ...tags.map((t) => ({ value: t.id, label: t.name })),
            ]}
            value={String(v)}
            onChange={(e) => set(e.target.value)}
          />
        );
      }
      const options =
        rule.field === "codec"
          ? codecs.map((c) => ({ value: c, label: c.toUpperCase() }))
          : rule.field === "bitDepth"
            ? [16, 24, 32].map((b) => ({ value: String(b), label: `${b}-bit` }))
            : sampleRates.map((r) => ({
                value: String(r),
                label: `${(r / 1000).toLocaleString("en")} kHz`,
              }));
      return (
        <SelectField
          label={label}
          hideLabel
          options={options}
          value={String(v)}
          onChange={(e) => set(rule.field === "codec" ? e.target.value : Number(e.target.value))}
        />
      );
    }
    case "bool":
      return (
        <SelectField
          label={label}
          hideLabel
          value={v === false ? "no" : "yes"}
          options={[
            { value: "yes", label: "Yes" },
            { value: "no", label: "No" },
          ]}
          onChange={(e) => set(e.target.value === "yes")}
        />
      );
    case "ago": {
      const a = (
        typeof v === "object" && !Array.isArray(v) ? v : { amount: 30, unit: "days" }
      ) as Ago;
      return (
        <span className="ta-smart-rule__pair">
          <TextField
            label={label}
            hideLabel
            type="number"
            inputMode="numeric"
            value={Number.isNaN(a.amount) ? "" : String(a.amount)}
            onChange={(e) => set({ ...a, amount: num(e.target.value) })}
          />
          <SelectField
            label={`Unit for rule ${n}`}
            hideLabel
            value={a.unit}
            options={[
              { value: "days", label: "days" },
              { value: "weeks", label: "weeks" },
              { value: "months", label: "months" },
            ]}
            onChange={(e) => set({ ...a, unit: e.target.value as Ago["unit"] })}
          />
        </span>
      );
    }
  }
}

/** Name, rules, sort and limit of a smart playlist. The dialog or sheet around it saves. */
export function SmartRuleEditor(props: SmartRuleEditorProps) {
  const { rules, onRules } = props;
  const setRule = (i: number, r: Rule) =>
    onRules({ ...rules, rules: rules.rules.map((x, j) => (j === i ? r : x)) });
  const overall = rulesError(rules);
  return (
    <div className="ta-smart-editor">
      <TextField
        label="Name"
        value={props.name}
        error={props.nameError}
        onChange={(e) => props.onName(e.target.value)}
      />
      <div className="ta-smart-editor__match">
        <span>Match</span>
        <Segmented
          label="Match"
          options={[
            { value: "all", label: "all" },
            { value: "any", label: "any" },
          ]}
          value={rules.match}
          onChange={(m) => onRules({ ...rules, match: m })}
        />
        <span>of these rules</span>
      </div>
      <ol className="ta-smart-editor__rules">
        {rules.rules.map((rule, i) => {
          const n = i + 1;
          const problem = ruleError(rule);
          return (
            <li key={i} className="ta-smart-rule">
              <div className="ta-smart-rule__row">
                <SelectField
                  label={`Field for rule ${n}`}
                  hideLabel
                  options={RULE_FIELDS}
                  value={rule.field}
                  onChange={(e) => setRule(i, changeField(rule, e.target.value as RuleField))}
                />
                <SelectField
                  label={`Comparison for rule ${n}`}
                  hideLabel
                  options={opsFor(rule.field)}
                  value={rule.op}
                  onChange={(e) => setRule(i, changeOp(rule, e.target.value as RuleOp))}
                />
                <ValueInput
                  rule={rule}
                  n={n}
                  codecs={props.codecs}
                  sampleRates={props.sampleRates}
                  tags={props.tags ?? []}
                  onChange={(r) => setRule(i, r)}
                />
                <IconButton
                  size="sm"
                  label={`Remove rule ${n}`}
                  icon={<X size={16} />}
                  disabled={rules.rules.length === 1}
                  onClick={() =>
                    onRules({ ...rules, rules: rules.rules.filter((_, j) => j !== i) })
                  }
                />
              </div>
              {problem && <p className="ta-field__error">{problem}</p>}
            </li>
          );
        })}
      </ol>
      <Button
        variant="ghost"
        icon={<Plus size={16} />}
        disabled={rules.rules.length >= MAX_RULES}
        onClick={() => onRules({ ...rules, rules: [...rules.rules, defaultRule()] })}
      >
        Add rule
      </Button>
      <div className="ta-smart-editor__options">
        <SelectField
          label="Sort"
          options={RULE_SORTS}
          value={rules.sort}
          onChange={(e) => onRules({ ...rules, sort: e.target.value as RuleSort })}
        />
        <TextField
          label="Limit"
          type="number"
          inputMode="numeric"
          min={1}
          max={10_000}
          hint="Leave empty for no limit."
          placeholder="No limit"
          value={rules.limit === null ? "" : String(rules.limit)}
          error={overall?.startsWith("Enter a limit") ? overall : null}
          onChange={(e) =>
            onRules({ ...rules, limit: e.target.value.trim() === "" ? null : num(e.target.value) })
          }
        />
      </div>
      <p className="ta-smart-editor__count ta-data" role="status">
        {props.count
          ? `${trackCount(props.count.trackCount)} · ${listeningLength(props.count.durationMs)}`
          : " "}
      </p>
    </div>
  );
}
