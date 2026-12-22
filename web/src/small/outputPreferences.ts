import { hostJson } from "../host";

export const smallSources = ["Session", "Live mixer", "Live clips", "Patterns", "Master FX", "Components"] as const;
export type SmallSource = typeof smallSources[number];

export interface OutputPreferences {
  enabled: boolean;
  source: SmallSource;
}

const endpoint = "/api/v1/small/output";
export const defaultOutput: OutputPreferences = { enabled: false, source: "Session" };

export async function readOutput(signal: AbortSignal): Promise<OutputPreferences> {
  const saved = await hostJson<OutputPreferences>(endpoint, { signal });
  if (typeof saved?.enabled !== "boolean" || !smallSources.includes(saved.source)) {
    throw new Error("Invalid SMALL settings");
  }
  return saved;
}

export function saveOutput(settings: OutputPreferences) {
  return hostJson<OutputPreferences>(endpoint, {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(settings),
  });
}
