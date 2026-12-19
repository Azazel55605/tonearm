import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { AlbumLookup, OnlineMetadata } from "./OnlineMetadata";

const releaseId = "11111111-1234-4567-89ab-0123456789ab";
const album = {
  albumId: 7,
  artist: "Lena",
  title: "Quiet",
  status: "review",
  candidates: [
    { id: releaseId, artist: "Lena", title: "Quiet", date: "2003", format: "CD", country: "DE" },
  ],
};
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("enables sources independently and leaves editions for explicit review", async () => {
  let settings = { musicBrainz: false, coverArt: false, lrclib: false };
  const decisions: unknown[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init: RequestInit) => {
      if (path === "/api/v1/library/enrichment") {
        if (init.method === "PUT") settings = JSON.parse(String(init.body));
        return Response.json({
          settings,
          pending: 0,
          matched: decisions.length,
          lyrics: 0,
          covers: 0,
          reviewCount: decisions.length ? 0 : 1,
          review: decisions.length ? [] : [album],
        });
      }
      expect(path).toBe("/api/v1/albums/7/enrichment");
      decisions.push(JSON.parse(String(init.body)));
      return Response.json({ ...album, status: "selected", releaseId, candidates: [] });
    }),
  );
  render(<OnlineMetadata />);
  const music = await screen.findByRole("checkbox", { name: /^MusicBrainz/ });
  fireEvent.click(music);
  fireEvent.click(await screen.findByText("Review matches (1)"));
  fireEvent.click(screen.getByText("Lena · Quiet"));
  expect(settings).toEqual({ musicBrainz: true, coverArt: false, lrclib: false });
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Use this release" }).disabled).toBe(
    true,
  );
  fireEvent.click(screen.getByLabelText("MusicBrainz release"));
  fireEvent.click(screen.getByRole("option", { name: /2003 · DE · CD/ }));
  expect(decisions).toEqual([]);
  expect(screen.getByText("Preview on MusicBrainz").getAttribute("href")).toBe(
    `https://musicbrainz.org/release/${releaseId}`,
  );
  fireEvent.click(screen.getByRole("button", { name: "Use this release" }));
  await waitFor(() => expect(screen.queryByText("Review matches (1)")).toBeNull());
  expect(decisions).toEqual([{ action: "select", releaseId }]);
});

it("lets an admin correct a match from an album and reports a failed save", async () => {
  const changed = vi.fn();
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_: string, init: RequestInit) => {
      if (init.method === "GET")
        return Response.json({ ...album, status: "matched", candidates: [] });
      const body = JSON.parse(String(init.body));
      if (body.action === "ignore")
        return Response.json({ ...album, status: "ignored", candidates: [] });
      expect(body).toEqual({ action: "select", releaseId });
      return Response.json({ error: { message: "No release found." } }, { status: 404 });
    }),
  );
  render(<AlbumLookup id={7} onChanged={changed} />);
  fireEvent.click(screen.getByText("Online album details"));
  fireEvent.change(await screen.findByLabelText("MusicBrainz release ID or link"), {
    target: { value: `https://musicbrainz.org/release/${releaseId}` },
  });
  fireEvent.click(screen.getByRole("button", { name: "Use this release" }));
  await screen.findByText("No release found.");
  expect(changed).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Use local album only" }));
  await screen.findByText("Using local album details and artwork only.");
  expect(changed).toHaveBeenCalledOnce();
});
