/** Print jobs: which cards and copies, the choices, and a preview that is never out of date. */
import { useCallback, useEffect, useState } from "react";
import { errorText } from "./bridge";
import { musicCards, type PrintJob, type PrintPreview } from "./musicCards";

export const COPIES_MAX = 24;
export type PrintDesign = Required<Omit<PrintJob, "cards">>;
export interface PrintRow {
  id: string;
  copies: number;
}

export const FORMATS = [
  { value: "wallet", label: "Wallet", size: "85.6 × 54 mm, like a bank card" },
  { value: "square", label: "Square", size: "88 × 88 mm" },
  { value: "postcard", label: "Postcard", size: "148 × 100 mm" },
] as const;
export const STYLES = [
  { value: "paper", label: "Paper", hint: "Light, with a coloured record" },
  { value: "ink", label: "Ink", hint: "Dark, with a glow from the cover" },
  { value: "sleeve", label: "Sleeve", hint: "The cover fills the card" },
] as const;
export const PAPERS = [
  { value: "a4", label: "A4" },
  { value: "letter", label: "US Letter" },
  { value: "single", label: "One card per page" },
] as const;

export const defaultDesign: PrintDesign = {
  format: "wallet",
  style: "paper",
  paper: "a4",
  cropMarks: true,
  artwork: true,
};

export const copiesOf = (rows: readonly PrintRow[]) => rows.reduce((n, r) => n + r.copies, 0);
/** The IDs in print order, one for every copy. */
export const cardsOf = (rows: readonly PrintRow[]) =>
  rows.flatMap((r) => Array.from({ length: r.copies }, () => r.id));

/** CSS pixels of the whole document, and the scale that fits it into `available`. */
export function cardFrame(sheet: PrintPreview, available: number) {
  const px = 96 / 25.4;
  const width = sheet.pageWidthMm * px;
  // On screen the document leaves 14 px under each page, including the last.
  const height = sheet.pages * sheet.pageHeightMm * px + (sheet.pages - 1) * 14;
  return { width, height, scale: available > 0 ? available / width : 0 };
}

interface Result {
  key: string;
  sheet: PrintPreview | null;
  error: string | null;
}

/**
 * Renders a job shortly after its last change. Replies to older jobs are dropped, and
 * `current` is null until the sheet matches the job, so an export is always what's shown.
 */
export function usePrintPreview(job: PrintJob | null, delay = 200) {
  const key = job ? JSON.stringify(job) : "";
  const [result, setResult] = useState<Result | null>(null);
  const [last, setLast] = useState<PrintPreview | null>(null);
  const [round, setRound] = useState(0);
  useEffect(() => {
    if (!key) return;
    let live = true;
    const timer = setTimeout(() => {
      musicCards.print(JSON.parse(key) as PrintJob).then(
        (sheet) => {
          if (!live) return;
          setResult({ key, sheet, error: null });
          setLast(sheet);
        },
        (e: unknown) => live && setResult({ key, sheet: null, error: errorText(e) }),
      );
    }, delay);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [key, delay, round]);
  const now = result?.key === key ? result : null;
  return {
    /** Exactly this job. */
    current: now?.sheet ?? null,
    /** The newest sheet, which may still show the previous choices. */
    shown: key ? (now?.sheet ?? last) : null,
    error: now?.error ?? null,
    retry: useCallback(() => {
      setResult(null);
      setRound((r) => r + 1);
    }, []),
  };
}
