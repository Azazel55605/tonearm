import { describe, it, expect, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import {
  albumMaterial,
  albumMaterials,
  personRecordings,
  type AlbumMaterial,
} from "./albumMaterials";
import { DownloadStore, usedBytes } from "./downloads";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), convertFileSrc: () => "" }));

describe("album material and credits", () => {
  it("uses the source library and only requests online art explicitly", async () => {
    const call = vi.mocked(invoke).mockClear();
    await albumMaterials(-2, true);
    await albumMaterials(2);
    await albumMaterials(2, true);
    await personRecordings("device", "a", 2, 4);
    await personRecordings("server", "a");
    expect(call.mock.calls).toEqual([
      ["local_get", { path: "albums/-2/materials" }],
      ["api_get", { path: "albums/2/materials" }],
      ["api_get", { path: "albums/2/materials?archive=true" }],
      ["local_get", { path: "people/a?offset=2&limit=4" }],
      ["api_get", { path: "people/a?offset=0&limit=100" }],
    ]);
  });
  it("reads one native document with the declared safe content type", async () => {
    const item: AlbumMaterial = {
      id: "test",
      kind: "pdf",
      mime: "application/pdf",
      bytes: 2,
      source: "file",
      sourceUrl: null,
      label: "Booklet",
    };
    for (const data of [[12, 34], new ArrayBuffer(2)]) {
      vi.mocked(invoke).mockResolvedValueOnce(data);
      const blob = await albumMaterial(-7, item);
      expect(invoke).toHaveBeenLastCalledWith("album_material", { albumId: -7, id: "test" });
      expect(blob.size).toBe(2);
      expect(blob.type).toBe("application/pdf");
    }
    await expect(
      albumMaterial(7, { ...item, mime: "text/html" } as unknown as AlbumMaterial),
    ).rejects.toThrow("Unsupported");
  });
  it("counts optional storage without marking any tracks downloaded", async () => {
    const store = new DownloadStore("account");
    vi.mocked(invoke)
      .mockResolvedValueOnce(null)
      .mockResolvedValueOnce({
        ...store.getSnapshot(),
        stored: { 1: 42 },
        materials: { 3: { bytes: 28, count: 1, waiting: false, error: null } },
      });
    await store.setAlbumMaterials(3, true);
    expect(invoke).toHaveBeenCalledWith("downloads_action", {
      account: "account",
      action: { kind: "setAlbumMaterials", albumId: 3, value: true },
    });
    expect(usedBytes(store.getSnapshot())).toBe(70);
    expect(store.getSnapshot().stored).toEqual({ 1: 42 });
  });
});
