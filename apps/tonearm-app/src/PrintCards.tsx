/** Printing cards: choose them, design the sheet, then export exactly what the preview shows. */
import { useId, useRef, useState, type ReactNode } from "react";
import { ArrowDown, ArrowUp, Download, Minus, Plus, Printer, X } from "lucide-react";
import { Button, Checkbox, Glass, IconButton, Segmented } from "@tonearm/design";
import { errorText } from "./bridge";
import { useCardHost } from "./cardHost";
import {
  COPIES_MAX,
  FORMATS,
  PAPERS,
  STYLES,
  cardsOf,
  copiesOf,
  defaultDesign,
  usePrintPreview,
  type PrintDesign,
  type PrintRow,
} from "./cardPrint";
import { CardSheetFrame } from "./CardSheetFrame";
import { CardArt, describeCard, useCardDetails, useCards } from "./CardsUi";
import { musicCards, type MusicCard } from "./musicCards";
import { Head } from "./screens";

const STEPS = ["Cards", "Design", "Export"] as const;
type Step = (typeof STEPS)[number];
const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
const mm = (n: number) => n.toLocaleString(undefined, { maximumFractionDigits: 1 });

/** One style, shown on the first card of the job. */
function StyleChoice({
  id,
  design,
  style,
  checked,
  name,
  onChoose,
}: {
  id: string;
  design: PrintDesign;
  style: (typeof STYLES)[number];
  checked: boolean;
  name: string;
  onChoose: () => void;
}) {
  const { shown, current } = usePrintPreview({
    cards: [id],
    format: design.format,
    artwork: design.artwork,
    paper: "single",
    style: style.value,
  });
  return (
    <label className="app-card-style">
      <input type="radio" name={name} checked={checked} onChange={onChoose} />
      <span className="app-card-style__art" data-format={design.format} aria-hidden="true">
        {shown && <CardSheetFrame sheet={shown} single stale={!current} />}
      </span>
      <span>{style.label}</span>
      <span className="ta-secondary">{style.hint}</span>
    </label>
  );
}

export function CardPrintScreen({
  initial,
  android,
}: {
  /** Cards to start with, in print order. */
  initial: string[];
  android: boolean;
}) {
  const version = useCardHost()?.version ?? 0;
  const { cards, error: listError, reload } = useCards(version);
  const detailsOf = useCardDetails(cards, version);
  const [rows, setRows] = useState<PrintRow[]>(() => initial.map((id) => ({ id, copies: 1 })));
  const [design, setDesign] = useState(defaultDesign);
  const top = useRef<HTMLDivElement>(null);
  const [step, showStep] = useState<Step>(initial.length ? "Design" : "Cards");
  const setStep = (next: Step) => {
    showStep(next);
    // The button that got here is often far down the page.
    top.current?.scrollIntoView?.({ block: "start" });
  };
  const [busy, setBusy] = useState(false);
  const [exported, setExported] = useState<{ html: string; path: string | null } | null>(null);
  const [exportError, setExportError] = useState<string | null>(null);
  const styleName = useId();

  // Cards revoked or changed to nothing meanwhile drop out of the job.
  const byId = new Map((cards ?? []).map((c) => [c.id, c]));
  const kept = cards ? rows.filter((r) => byId.has(r.id)) : rows;
  const copies = copiesOf(kept);
  const full = copies >= COPIES_MAX;
  const single = design.paper === "single";
  const { current, shown, error, retry } = usePrintPreview(
    copies ? { cards: cardsOf(kept), ...design, cropMarks: design.cropMarks && !single } : null,
  );
  const change = (next: Partial<PrintDesign>) => setDesign((d) => ({ ...d, ...next }));
  const edit = (id: string, by: number) =>
    setRows(
      kept.flatMap((r) =>
        r.id !== id ? [r] : r.copies + by > 0 ? [{ ...r, copies: r.copies + by }] : [],
      ),
    );
  const move = (from: number, by: number) => {
    const next = [...kept];
    next.splice(from + by, 0, ...next.splice(from, 1));
    setRows(next);
  };
  const save = async () => {
    if (!current) return;
    setBusy(true);
    setExportError(null);
    setExported(null);
    try {
      setExported({ html: current.html, path: await musicCards.export(current) });
    } catch (e) {
      setExportError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const format = FORMATS.find((f) => f.value === design.format);
  const first = kept[0]?.id;
  const others = (cards ?? []).filter((c) => !kept.some((r) => r.id === c.id));
  const line = (card: MusicCard, actions: ReactNode) => {
    const details = detailsOf(card);
    return (
      <li key={card.id} className="app-print__row">
        <CardArt card={card} details={details} />
        <span className="app-cards__text">
          <span className="app-cards__label">{card.label}</span>
          <span className="ta-secondary">{describeCard(card, details)}</span>
        </span>
        <span className="app-print__row-actions">{actions}</span>
      </li>
    );
  };

  const preview = (
    <section
      className="app-print__preview"
      aria-label="Sheet preview"
      aria-busy={!current && !error}
    >
      {error ? (
        <div role="alert" className="app-print__problem">
          <p className="app-error">{error}</p>
          <div className="app-card-actions">
            <Button size="sm" onClick={() => setStep("Cards")}>
              Change cards or copies
            </Button>
            {design.artwork && (
              <Button size="sm" onClick={() => change({ artwork: false })}>
                Leave out cover art
              </Button>
            )}
            <Button size="sm" variant="ghost" onClick={retry}>
              Try again
            </Button>
          </div>
        </div>
      ) : shown ? (
        <CardSheetFrame sheet={shown} stale={!current} />
      ) : (
        <p role="status">Drawing the sheet…</p>
      )}
      {current && (
        <p className="ta-secondary">
          {count(current.pages, "page", "pages")} · {count(copies, "card", "cards")}
          {!single && ` · up to ${current.perPage} per page`}
        </p>
      )}
    </section>
  );

  return (
    <div className="app-print" ref={top}>
      <Head title="Print music cards" />
      <ol className="app-print__steps">
        {STEPS.map((name, i) => (
          <li key={name}>
            <button
              type="button"
              aria-current={step === name ? "step" : undefined}
              disabled={i > 0 && !copies}
              onClick={() => setStep(name)}
            >
              <span className="ta-data">{i + 1}</span> {name}
            </button>
          </li>
        ))}
      </ol>

      {step === "Cards" && (
        <div className="app-print__cards">
          {listError && (
            <div className="app-card-actions">
              <p className="app-error" role="alert">
                {listError}
              </p>
              <Button size="sm" onClick={reload}>
                Try again
              </Button>
            </div>
          )}
          {!cards && !listError && <p role="status">Loading your cards…</p>}
          <section aria-labelledby="print-chosen">
            <h2 id="print-chosen" className="ta-title">
              On the sheet
            </h2>
            <p className="ta-secondary" role="status">
              {copies
                ? `${copies} of up to ${COPIES_MAX} copies, printed in this order.`
                : "Add the cards you want to print."}
            </p>
            <ul className="app-print__rows">
              {kept.map((r, i) => {
                const card = byId.get(r.id);
                if (!card) return null;
                return line(
                  card,
                  <>
                    <IconButton
                      label={`Move ${card.label} up`}
                      icon={<ArrowUp size={16} />}
                      disabled={i === 0}
                      onClick={() => move(i, -1)}
                    />
                    <IconButton
                      label={`Move ${card.label} down`}
                      icon={<ArrowDown size={16} />}
                      disabled={i === kept.length - 1}
                      onClick={() => move(i, 1)}
                    />
                    <span
                      className="app-print__copies"
                      role="group"
                      aria-label={`Copies of ${card.label}`}
                    >
                      <IconButton
                        label="One copy fewer"
                        icon={<Minus size={16} />}
                        disabled={r.copies === 1}
                        onClick={() => edit(r.id, -1)}
                      />
                      <output className="ta-data">{r.copies}</output>
                      <IconButton
                        label="One more copy"
                        icon={<Plus size={16} />}
                        disabled={full}
                        onClick={() => edit(r.id, 1)}
                      />
                    </span>
                    <IconButton
                      label={`Take ${card.label} off the sheet`}
                      icon={<X size={16} />}
                      onClick={() => edit(r.id, -r.copies)}
                    />
                  </>,
                );
              })}
            </ul>
          </section>
          {others.length > 0 && (
            <section aria-labelledby="print-others">
              <h2 id="print-others" className="ta-title">
                Your other cards
              </h2>
              <ul className="app-print__rows">
                {others.map((card) =>
                  line(
                    card,
                    <Button
                      size="sm"
                      aria-label={`Add ${card.label}`}
                      disabled={full || !detailsOf(card)?.preview}
                      onClick={() => setRows([...kept, { id: card.id, copies: 1 }])}
                    >
                      Add
                    </Button>,
                  ),
                )}
              </ul>
            </section>
          )}
          <div>
            <Button variant="primary" disabled={!copies} onClick={() => setStep("Design")}>
              Design the cards
            </Button>
          </div>
        </div>
      )}

      {step !== "Cards" && copies > 0 && (
        <div className="app-print__body">
          {preview}
          {step === "Design" ? (
            <Glass as="section" className="app-print__controls" aria-label="Design">
              <div className="app-print__field">
                <span className="ta-label">Size</span>
                <Segmented
                  label="Size"
                  options={FORMATS}
                  value={design.format}
                  onChange={(f) => change({ format: f })}
                />
                <span className="ta-secondary">{format?.size}</span>
              </div>
              {first && (
                <fieldset className="app-print__field app-card-styles">
                  <legend className="ta-label">Style</legend>
                  {STYLES.map((s) => (
                    <StyleChoice
                      key={s.value}
                      id={first}
                      design={design}
                      style={s}
                      name={styleName}
                      checked={design.style === s.value}
                      onChoose={() => change({ style: s.value })}
                    />
                  ))}
                </fieldset>
              )}
              <Checkbox
                label="Cover art"
                hint="Without it, cards show a drawn cover in their own colour."
                checked={design.artwork}
                onChange={(e) => change({ artwork: e.target.checked })}
              />
              <div className="app-print__field">
                <span className="ta-label">Paper</span>
                <Segmented
                  label="Paper"
                  options={PAPERS}
                  value={design.paper}
                  onChange={(p) => change({ paper: p })}
                />
              </div>
              <Checkbox
                label="Crop marks"
                hint={
                  single ? "Each page is already the size of the card." : "Thin lines to cut along."
                }
                checked={design.cropMarks && !single}
                disabled={single}
                onChange={(e) => change({ cropMarks: e.target.checked })}
              />
              <div>
                <Button variant="primary" onClick={() => setStep("Export")}>
                  Continue to export
                </Button>
              </div>
            </Glass>
          ) : (
            <Glass as="section" className="app-print__controls" aria-label="Export">
              <dl className="app-print__facts">
                <div>
                  <dt>Card size</dt>
                  <dd className="ta-data">
                    {current ? `${mm(current.widthMm)} × ${mm(current.heightMm)} mm` : "…"}
                  </dd>
                </div>
                <div>
                  <dt>Paper</dt>
                  <dd className="ta-data">
                    {current ? `${mm(current.pageWidthMm)} × ${mm(current.pageHeightMm)} mm` : "…"}
                  </dd>
                </div>
                <div>
                  <dt>Sheets</dt>
                  <dd className="ta-data">{current?.pages ?? "…"}</dd>
                </div>
                <div>
                  <dt>Cards</dt>
                  <dd className="ta-data">{copies}</dd>
                </div>
              </dl>
              <div>
                <Button
                  variant="primary"
                  icon={android ? <Printer size={16} /> : <Download size={16} />}
                  disabled={!current || busy}
                  onClick={() => void save()}
                >
                  {busy
                    ? android
                      ? "Opening the print dialog…"
                      : "Saving…"
                    : android
                      ? "Print or save as PDF"
                      : "Save to Downloads"}
                </Button>
              </div>
              {exportError && (
                <p className="app-error" role="alert">
                  {exportError}
                </p>
              )}
              {exported && exported.html === current?.html && (
                <div role="status" className="app-print__done">
                  {exported.path === null ? (
                    <p>
                      Android is opening its print dialog. Choose a printer or Save as PDF there.
                    </p>
                  ) : (
                    <>
                      <p>Saved as</p>
                      <p className="ta-data app-print__path">{exported.path}</p>
                    </>
                  )}
                </div>
              )}
              <div className="app-print__help ta-secondary">
                <p>
                  {android
                    ? "In the print dialog:"
                    : "Open the file in a browser and choose Print, then a printer or Save as PDF. Use these settings:"}
                </p>
                <ul>
                  <li>Actual size, or 100%</li>
                  <li>
                    {single
                      ? "Paper the size of the card. Check that your printer takes it, or use A4 with crop marks."
                      : `${design.paper === "a4" ? "A4" : "US Letter"} paper`}
                  </li>
                  <li>No margins, headers or footers</li>
                  <li>Background graphics on</li>
                </ul>
                <p>Scan one card before you print a stack.</p>
              </div>
            </Glass>
          )}
        </div>
      )}
    </div>
  );
}
