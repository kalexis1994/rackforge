import { useEffect, useState } from "react";
import { connectController, type LinkStatus } from "./controllerLink";
import { defaultOutput, readOutput, saveOutput, type OutputPreferences } from "./outputPreferences";

export interface SmallOutput extends OutputPreferences {
  status: LinkStatus;
  busy: boolean;
  warning?: string;
  change: (preferences: OutputPreferences) => void;
}

// Mount once in the workspace so changing routes cannot interrupt a live controller.
export function useSmallOutput(available: boolean): SmallOutput | null {
  const [preferences, setPreferences] = useState(defaultOutput);
  const [busy, setBusy] = useState(available);
  const [warning, setWarning] = useState<string>();
  const [status, setStatus] = useState<LinkStatus>("waiting");
  const { enabled, source } = preferences;

  useEffect(() => {
    if (!available) return;
    const controller = new AbortController();
    const { signal } = controller;
    readOutput(signal)
      .then(saved => {
        if (!signal.aborted) setPreferences(saved);
      })
      .catch(() => {
        if (!signal.aborted) setWarning("Could not load the display settings. Output is off.");
      })
      .finally(() => {
        if (!signal.aborted) setBusy(false);
      });
    return () => controller.abort();
  }, [available]);

  useEffect(() => {
    if (available && enabled) return connectController(source, setStatus);
  }, [available, enabled, source]);

  if (!available) return null;
  return {
    enabled, source, status, busy, warning,
    change(next) {
      if (busy || (next.enabled === enabled && next.source === source)) return;
      setStatus("waiting");
      setPreferences(next);
      setBusy(true);
      setWarning(undefined);
      saveOutput(next)
        .catch(() => setWarning("Could not save this change. It applies only until Desktop closes."))
        .finally(() => setBusy(false));
    },
  };
}
