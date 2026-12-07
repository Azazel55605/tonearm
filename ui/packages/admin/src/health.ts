export interface Health {
  status: string;
  version: string;
}

export type HealthState =
  { kind: "loading" } | { kind: "ok"; health: Health } | { kind: "error"; message: string };

export async function fetchHealth(fetchImpl: typeof fetch = fetch): Promise<HealthState> {
  try {
    const res = await fetchImpl("/healthz");
    if (!res.ok)
      return { kind: "error", message: `The server answered with status ${res.status}.` };
    const body = (await res.json()) as Partial<Health>;
    if (typeof body.status !== "string" || typeof body.version !== "string") {
      return { kind: "error", message: "The server sent a health report this version can't read." };
    }
    return { kind: "ok", health: { status: body.status, version: body.version } };
  } catch {
    return { kind: "error", message: "Can't reach the server. Check that it is running." };
  }
}
