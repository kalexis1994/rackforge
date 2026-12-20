import { useCallback, useEffect, useRef, useState } from "react";
import { decodeFrame, type DisplayFrame, type Gesture, type DisplayProfile } from "./surface";

export const smallSources = ["Session", "Components", "Live mixer", "Live clips", "Patterns", "Master FX"] as const;
export type SmallSource = typeof smallSources[number];

// One exchange at a time. Never retry a write when the outcome is unknown.
export function useSmallSurface(size: DisplayProfile, source: SmallSource) {
  const [frame, setFrame] = useState<(DisplayFrame & { source: SmallSource }) | null>(null);
  const [offline, setOffline] = useState(false);
  const enqueue = useRef<(gesture: Gesture) => void>(() => {});
  const send = useCallback((gesture: Gesture) => enqueue.current(gesture), []);
  const { width, height, format } = size;
  useEffect(() => {
    const gallery = source === "Components";
    const mixer = source === "Live mixer";
    const clips = source === "Live clips";
    const controller = new AbortController();
    const queue: Gesture[] = [];
    let timer: number | undefined;
    let pending = false;
    let ready = false;
    let revision = 0;
    let followUntil = 0;
    let animated = false;
    async function exchange() {
      if (pending || controller.signal.aborted) return;
      window.clearTimeout(timer);
      pending = true;
      const gesture = queue.shift();
      try {
        const response = await fetch(`/api/v1/small?width=${width}&height=${height}&format=${format}&gallery=${gallery}&mixer=${mixer}&clips=${clips}&patterns=${source === "Patterns"}&effects=${source === "Master FX"}&known=${revision}`, {
          method: gesture ? "POST" : "GET",
          signal: controller.signal,
          cache: "no-store",
          headers: gesture ? { "Content-Type": "application/json" } : undefined,
          body: gesture ? JSON.stringify(gesture) : undefined,
        });
        if (controller.signal.aborted) return;
        if (response.status === 204 && revision && !gesture) return;
        if (!response.ok) throw new Error("SMALL unavailable");
        const next = decodeFrame(await response.json(), { width, height, format });
        if (controller.signal.aborted) return;
        // Follow moving controls closely while the host is publishing frames.
        if (!gallery && revision && next.revision !== revision) followUntil = performance.now() + 500;
        animated = next.animated;
        revision = next.revision;
        setFrame({ ...next, source });
        setOffline(false);
        ready = true;
      } catch {
        if (controller.signal.aborted) return;
        queue.length = 0;
        revision = 0;
        ready = false;
        setOffline(true);
      } finally {
        pending = false;
        if (!controller.signal.aborted) {
          const pollDelay = animated ? 55 : gallery ? 350 : performance.now() < followUntil ? 32 : 120;
          timer = window.setTimeout(exchange, queue.length ? 0 : ready ? pollDelay : 1800);
        }
      }
    }
    enqueue.current = (gesture) => {
      if (!ready || queue.length >= 32) return;
      queue.push(gesture);
      void exchange();
    };
    void exchange();
    return () => {
      controller.abort();
      window.clearTimeout(timer);
      enqueue.current = () => {};
    };
  }, [width, height, format, source]);
  return { frame: frame?.width === width && frame.height === height && frame.format === format && frame.source === source ? frame : null, offline, send };
}
