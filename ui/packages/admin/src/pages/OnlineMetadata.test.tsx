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

it("only saves AcoustID consent explicitly and lets an admin review uncertain recordings", async () => {
  const match = {
    trackId: 7,
    title: "Quiet",
    artist: "Lena",
    album: "Inlet",
    durationMs: 182000,
    enabled: true,
    status: "review",
    source: "taggedId",
    taggedId: releaseId,
    candidates: [
      { recordingId: releaseId, artist: "Lena", title: "Quiet", duration: 182, score: 0.83 },
    ],
  };
  const writes: unknown[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init: RequestInit) => {
      if (init.method === "PUT") writes.push(JSON.parse(String(init.body)));
      if (path === "/api/v1/tracks/7/acoustid")
        return Response.json({ ...match, status: "selected", recordingId: releaseId });
      return Response.json({
        enabled: writes.length > 0,
        mode: "missing",
        hasApplicationKey: writes.length > 0,
        hasUserKey: writes.length > 0,
        tagged: 4,
        fingerprints: 2,
        matched: 0,
        pending: 0,
        missing: 0,
        failed: 0,
        reviewCount: writes.length === 1 ? 1 : 0,
        review: writes.length === 1 ? [match] : [],
      });
    }),
  );
  const { AcoustidSettings } = await import("./Acoustid");
  render(<AcoustidSettings />);
  fireEvent.click(screen.getByText("AcoustID · Identify recordings"));
  await screen.findByText(/4 tracks with AcoustID/);
  fireEvent.click(screen.getByText("Enable AcoustID"));
  const app = screen.getByLabelText("Application key") as HTMLInputElement;
  fireEvent.change(app, { target: { value: "sample-app" } });
  fireEvent.change(screen.getByLabelText("User key"), { target: { value: "sample-user" } });
  expect(writes).toEqual([]);
  fireEvent.click(screen.getByText("Save AcoustID settings"));
  fireEvent.click(await screen.findByText("Lena · Quiet", { selector: "summary" }));
  expect(writes[0]).toEqual({
    enabled: true,
    mode: "missing",
    applicationKey: "sample-app",
    userKey: "sample-user",
  });
  expect(app.value).toBe("");
  expect(screen.getByText(/83% match/)).toBeTruthy();
  fireEvent.click(screen.getByText("Use recording"));
  await waitFor(() => expect(writes[1]).toEqual({ action: "select", recordingId: releaseId }));
});
