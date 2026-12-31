import { useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useNoticeStore } from "./notices";

export const LISTENBRAINZ_URL = "https://listenbrainz.org/settings/";
export const DISCORD_URL = "https://discord.com/developers/applications";

/** Opens a page in the browser. When that fails the link is copied instead. */
export function useOpenLink() {
  const notices = useNoticeStore();
  return useCallback(
    (url: string) =>
      void invoke("open_link", { url }).catch(async () => {
        try {
          await navigator.clipboard.writeText(url);
          notices?.show({
            id: "open-link",
            message: "Couldn’t open your browser. Copied the link instead.",
          });
        } catch {
          notices?.show({
            id: "open-link",
            tone: "problem",
            message: "Couldn’t open your browser",
          });
        }
      }),
    [notices],
  );
}
