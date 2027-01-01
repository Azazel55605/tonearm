import { afterEach, describe, expect, it, vi } from "vitest";
import { errorMessage, plainReason } from "./api";
import { pollWhileVisible } from "./poll";
import { pageFromHash } from "./usePage";

afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe("page addresses", () => {
  it("open the page they name, and the overview for anything else", () => {
    expect(pageFromHash("#/scans")).toBe("scans");
    expect(pageFromHash("")).toBe("overview");
    expect(pageFromHash("#/nowhere")).toBe("overview");
  });
});

describe("pollWhileVisible", () => {
  it("waits while the tab is hidden and catches up when it returns", () => {
    vi.useFakeTimers();
    const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
    const run = vi.fn();
    const stop = pollWhileVisible(run, 1000);
    vi.advanceTimersByTime(2000);
    const shown = run.mock.calls.length;
    expect(shown).toBeGreaterThanOrEqual(2);
    hidden.mockReturnValue(true);
    document.dispatchEvent(new Event("visibilitychange"));
    vi.advanceTimersByTime(5000);
    expect(run).toHaveBeenCalledTimes(shown);
    hidden.mockReturnValue(false);
    document.dispatchEvent(new Event("visibilitychange"));
    expect(run).toHaveBeenCalledTimes(shown + 1);
    stop();
    vi.advanceTimersByTime(5000);
    expect(run).toHaveBeenCalledTimes(shown + 1);
  });
});

describe("error texts", () => {
  it("keep technical details out of the page", () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    expect(errorMessage(new TypeError("x is undefined"))).not.toContain("undefined");
    expect(plainReason("Permission denied (os error 13)")).toBe("Permission denied");
  });
});
