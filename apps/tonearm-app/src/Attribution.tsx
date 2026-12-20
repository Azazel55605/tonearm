/** Links to outside pages and Internet Archive attribution. */
import { Copy } from "lucide-react";
import { Button } from "@tonearm/design";
import { useNoticeStore } from "./notices";
import type { ArchiveSource } from "./providers";

/**
 * Copies an outside link. The app has no way to open a browser, so the
 * button says what it does.
 */
export function CopyLink({ url, label }: { url: string; label: string }) {
  const notices = useNoticeStore();
  return (
    <Button
      variant="ghost"
      size="sm"
      icon={<Copy size={16} />}
      className="app-copy-link"
      title={url}
      onClick={() =>
        void navigator.clipboard.writeText(url).then(
          () => notices?.show({ id: "copy-link", message: "Copied the link" }),
          () =>
            notices?.show({ id: "copy-link", tone: "problem", message: "Couldn’t copy the link" }),
        )
      }
    >
      {label}
    </Button>
  );
}

/** Where an Internet Archive recording comes from and the terms it's shared under. */
export function ArchiveAttribution({ source }: { source: ArchiveSource }) {
  return (
    <div className="app-attribution" aria-label="Source">
      <p className="ta-secondary">
        From the Internet Archive. Items can have different terms; check them before sharing.
      </p>
      {source.rights && (
        <p className="app-attribution__rights">
          <span className="ta-label">Rights</span> {source.rights}
        </p>
      )}
      <div className="app-attribution__links">
        <CopyLink url={source.url} label="Copy Internet Archive link" />
        {source.license && <CopyLink url={source.license} label="Copy license link" />}
      </div>
    </div>
  );
}
