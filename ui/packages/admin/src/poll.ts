/**
 * Runs `load` now and then every `ms`, but only while the tab can be seen. Coming back to the
 * tab loads at once. Returns a function that stops.
 */
export function pollWhileVisible(load: () => unknown, ms: number) {
  let timer: ReturnType<typeof setInterval> | undefined;
  const update = () => {
    clearInterval(timer);
    timer = undefined;
    if (document.hidden) return;
    void load();
    timer = setInterval(() => void load(), ms);
  };
  update();
  document.addEventListener("visibilitychange", update);
  return () => {
    clearInterval(timer);
    document.removeEventListener("visibilitychange", update);
  };
}
