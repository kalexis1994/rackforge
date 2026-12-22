import { useEffect, useState } from "react";
import { connectController, type LinkStatus } from "./controllerLink";
import { defaultOutput, readDestinations, readOutput, saveOutput, type OutputPreferences, type SmallDestination } from "./outputPreferences";

export interface SmallOutput extends OutputPreferences {
  status: LinkStatus;
  destinations: SmallDestination[];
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
  const [destinations, setDestinations] = useState<SmallDestination[]>([]);
  const { enabled, source, transport, controller } = preferences;

  useEffect(() => {
    if (!available) return;
    const controller = new AbortController();
    const { signal } = controller;
    readDestinations(signal)
      .then(items => {
        if (!signal.aborted) setDestinations(items);
      })
      .catch(() => {
        if (!signal.aborted) setWarning("Could not list compatible controllers.");
      });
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
    if (available && enabled) return connectController(source, transport, setStatus, controller);
  }, [available, enabled, source, transport, controller]);

  if (!available) return null;
  return {
    enabled, source, transport, controller, destinations, status, busy, warning,
    change(next) {
      if (busy || (next.enabled === enabled && next.source === source && next.transport === transport && next.controller === controller)) return;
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
