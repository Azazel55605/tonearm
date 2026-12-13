/** The sleep timer runs in native code; this follows it and changes it. */
import { useCallback, useEffect, useState } from "react";
import type { SleepChoice, SleepTimerState } from "@tonearm/design";
import { errorText, inTauri, sleep } from "./bridge";
import { useNoticeStore } from "./notices";

export function useSleepTimer(): {
  state: SleepTimerState;
  choose: (choice: SleepChoice) => void;
} | null {
  const [state, setState] = useState<SleepTimerState | null>(null);
  const notices = useNoticeStore();
  useEffect(() => {
    if (!inTauri()) return;
    let live = true;
    sleep.get().then(
      (s) => {
        if (live) setState(s);
      },
      () => undefined,
    );
    const stops = [
      sleep.listen((s) => setState(s)),
      sleep.onError((message) => notices?.show({ id: "sleep", message, tone: "problem" })),
    ];
    return () => {
      live = false;
      for (const stop of stops) void stop.then((unlisten) => unlisten());
    };
  }, [notices]);
  const choose = useCallback(
    (choice: SleepChoice) => {
      sleep
        .set(choice.mode, choice.mode === "minutes" ? choice.minutes : undefined)
        .then(setState, (e: unknown) =>
          notices?.show({ id: "sleep", message: errorText(e), tone: "problem" }),
        );
    },
    [notices],
  );
  return state && { state, choose };
}
