import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Printer } from "lucide-react";
import { Button, Checkbox, Dialog, SelectField } from "@tonearm/design";
import { api, errorMessage } from "../api";
import type { Card, PrintSettings, Proof } from "../musicCards";

const defaults: PrintSettings = {
  format: "wallet",
  paper: "single",
  style: "paper",
  artwork: true,
  cropMarks: true,
};

/** Display and print the very same self-contained, script-free server document. */
export function ReprintCard({ card, close }: { card: Card; close: () => void }) {
  const [settings, setSettings] = useState(defaults);
  const [proof, setProof] = useState<Proof | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [ready, setReady] = useState(false);
  const preview = useRef<HTMLDivElement>(null);
  const frame = useRef<HTMLIFrameElement>(null);
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const el = preview.current;
    if (!el) return;
    const measure = () => setWidth(el.clientWidth);
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  useEffect(() => {
    let live = true;
    const timer = setTimeout(
      () =>
        void api.musicCards.print(card.id, settings).then(
          (result) => live && setProof(result),
          (e: unknown) => live && setError(errorMessage(e)),
        ),
      120,
    );
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [card.id, settings]);
  const change = (patch: Partial<PrintSettings>) => {
    setError(null);
    setProof(null);
    setReady(false);
    setSettings({ ...settings, ...patch });
  };
  const px = 96 / 25.4;
  const w = (proof?.pageWidthMm ?? 0) * px;
  const h = (proof?.pageHeightMm ?? 0) * px;
  const scale = width && w ? width / w : 1;
  return (
    <Dialog
      open
      className="ta-dialog--wide admin-dialog"
      onClose={close}
      title="Reprint music card"
      actions={
        <>
          <Button onClick={close}>Close</Button>
          <Button
            variant="primary"
            icon={<Printer size={16} />}
            disabled={!proof || !ready}
            onClick={() => frame.current?.contentWindow?.print()}
          >
            Print or save PDF
          </Button>
        </>
      }
    >
      <div className="admin-stack admin-card-details">
        <p>
          <strong>{card.label}</strong> · {card.username}
        </p>
        <div className="admin-card-print">
          <div
            ref={preview}
            className="admin-card-proof"
            style={{ blockSize: proof ? h * scale : undefined }}
          >
            {proof ? (
              <iframe
                ref={frame}
                title="Print preview"
                sandbox="allow-same-origin allow-modals"
                srcDoc={proof.html}
                tabIndex={-1}
                scrolling="no"
                onLoad={() => setReady(true)}
                style={{ width: w, height: h, transform: `scale(${scale})` }}
              />
            ) : error ? (
              <p className="admin-error" role="alert">
                {error}
              </p>
            ) : (
              <p role="status">Preparing preview…</p>
            )}
          </div>
          <div className="admin-stack">
            <SelectField
              label="Card size"
              value={settings.format}
              options={[
                { value: "wallet", label: "Wallet · 85.6 × 54 mm" },
                { value: "square", label: "Square · 88 × 88 mm" },
                { value: "postcard", label: "Postcard · 148 × 100 mm" },
              ]}
              onChange={(e) => change({ format: e.target.value as PrintSettings["format"] })}
            />
            <SelectField
              label="Style"
              value={settings.style}
              options={[
                { value: "paper", label: "Paper" },
                { value: "ink", label: "Ink" },
                { value: "sleeve", label: "Sleeve" },
              ]}
              onChange={(e) => change({ style: e.target.value as PrintSettings["style"] })}
            />
            <SelectField
              label="Paper"
              value={settings.paper}
              options={[
                { value: "single", label: "Card only" },
                { value: "a4", label: "A4" },
                { value: "letter", label: "US Letter" },
              ]}
              onChange={(e) => change({ paper: e.target.value as PrintSettings["paper"] })}
            />
            <Checkbox
              label="Include cover art"
              checked={settings.artwork}
              onChange={(e) => change({ artwork: e.target.checked })}
            />
            {settings.paper !== "single" && (
              <Checkbox
                label="Show cut marks"
                checked={settings.cropMarks}
                onChange={(e) => change({ cropMarks: e.target.checked })}
              />
            )}
          </div>
        </div>
        <p className="ta-secondary">
          Print at 100% scale with background graphics enabled. Reprinting keeps the same code and
          sharing settings.
        </p>
      </div>
    </Dialog>
  );
}
