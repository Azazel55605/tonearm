import { describe, expect, it } from "vitest";
import { appInfo, engineSelfTest, inTauri } from "./bridge";

describe("bridge outside Tauri", () => {
  it("reports no backend instead of failing", async () => {
    expect(inTauri()).toBe(false);
    expect(await appInfo()).toBeNull();
    expect(await engineSelfTest()).toBeNull();
  });
});
