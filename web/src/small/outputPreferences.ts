import { hostJson } from "../host";

export const smallSources = ["Session", "Live mixer", "Live clips", "Patterns", "Master FX", "Components"] as const;
export type SmallSource = typeof smallSources[number];

export type SmallTransport = "usb" | "emulator";

export interface OutputPreferences {
  enabled: boolean;
  source: SmallSource;
  transport: SmallTransport;
  controller?: string;
}

export interface SmallDestination {
  id: string;
  name: string;
  display: { width: number; height: number; format: string; max_fps: number };
}

export function readDestinations(signal: AbortSignal) {
  return hostJson<SmallDestination[]>("/api/v1/small/destinations", { signal });
}

const endpoint = "/api/v1/small/output";
export const defaultOutput: OutputPreferences = { enabled: false, source: "Session", transport: "usb" };

export async function readOutput(signal: AbortSignal): Promise<OutputPreferences> {
  const saved = await hostJson<OutputPreferences>(endpoint, { signal });
  if (
    typeof saved?.enabled !== "boolean" ||
    !smallSources.includes(saved.source) ||
    (saved.transport !== "usb" && saved.transport !== "emulator")
  ) {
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
