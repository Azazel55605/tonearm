/** Calls into the Rust side when running inside Tauri; reports that it isn't otherwise. */
import { invoke } from "@tauri-apps/api/core";
import { parseSignalPath, type SignalPath } from "@tonearm/design";

export const inTauri = () => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export interface AppInfo {
  version: string;
  os: string;
  arch: string;
  family: string;
  mobile: boolean;
  debug: boolean;
}

export async function appInfo(): Promise<AppInfo | null> {
  return inTauri() ? invoke<AppInfo>("app_info") : null;
}

/** A Signal Path produced by the Rust engine crates (test signal through the in-memory output). */
export async function engineSelfTest(): Promise<SignalPath | null> {
  return inTauri() ? parseSignalPath(await invoke("engine_self_test")) : null;
}
