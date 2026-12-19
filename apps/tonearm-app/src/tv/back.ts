import { useEffect, useEffectEvent, useSyncExternalStore } from "react";
import { onBackButtonPress } from "@tauri-apps/api/app";
import { inTauri } from "../bridge";
import { dismissTvPopup, tvPopupOpen, watchTvPopups } from "../tvRemote";

/** Call once in the TV shell. At the root, let Android handle Back normally. */
export function useTvBack(canGoBack: boolean, back: () => void) {
  const popup = useSyncExternalStore(watchTvPopups, tvPopupOpen);
  const intercept = canGoBack || popup;
  const onBack = useEffectEvent(() => {
    if (!dismissTvPopup() && canGoBack) back();
  });
  useEffect(() => {
    if (!intercept || !inTauri()) return;
    let active = true;
    const pending = onBackButtonPress(() => {
      if (active) onBack();
    });
    return () => {
      active = false;
      void pending.then((listener) => listener.unregister());
    };
  }, [intercept]);
}
