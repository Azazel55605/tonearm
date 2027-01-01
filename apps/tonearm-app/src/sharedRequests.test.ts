import { renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { errorText } from "./bridge";
import { makePlaylistApi, PlaylistStore, type Send } from "./playlists";
import { useRevision } from "./useLibraryData";

describe("PlaylistStore.ensure", () => {
  it("shares one request between views that open together", async () => {
    const asked = vi.fn();
    const send: Send = <T>() => {
      asked();
      return Promise.resolve([] as T);
    };
    const store = new PlaylistStore({
      server: makePlaylistApi(send),
      device: makePlaylistApi(send),
    });
    await Promise.all([store.ensure("server"), store.ensure("server")]);
    expect(asked).toHaveBeenCalledTimes(1);
    await store.ensure("server");
    expect(asked).toHaveBeenCalledTimes(2);
  });
});

describe("useRevision", () => {
  it("counts changes from the first revision it learns, which isn't a change itself", () => {
    const { result, rerender } = renderHook(({ r }: { r: number | undefined }) => useRevision(r), {
      initialProps: { r: undefined as number | undefined },
    });
    expect(result.current).toBe(0);
    rerender({ r: 7 });
    expect(result.current).toBe(0);
    rerender({ r: 8 });
    expect(result.current).toBe(1);
  });
});

describe("errorText", () => {
  it("shows messages written for people and hides programming errors", () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    expect(errorText("Can't reach the server")).toBe("Can't reach the server");
    expect(errorText(new TypeError("x is undefined"))).toBe("Something went wrong. Try again.");
  });
});
