/** Web Audio's historical render quantum, and the sizes offered by browsers
 * that expose variable render quanta. A hint may still be ignored by the UA. */
export const DEFAULT_WEB_BUFFER_FRAMES = 128;
export const PREFERRED_WEB_BUFFER_FRAMES = 256;
export const VARIABLE_WEB_BUFFER_FRAMES = [64, 128, 256, 512] as const;
export const WEB_BUFFER_STORAGE_KEY = "rackforge.web.audio.buffer_frames";

/** A diagnostic launch can bypass the pool without rewriting the player's preference. */
export function webRenderMode(search: string, saved: "serial" | "auto") {
  return new URLSearchParams(search).get("dsp") === "serial" ? "serial" : saved;
}

export function webStreamHealth(running: boolean, missed: number, deferred: number) {
  if (!running) return "lost";
  // Totals cover the lifetime of the current pools, not just the last block.
  return missed || deferred ? "warning" : "running";
}

export function webBufferChoices(variableQuanta: boolean): number[] {
  return variableQuanta ? [...VARIABLE_WEB_BUFFER_FRAMES] : [DEFAULT_WEB_BUFFER_FRAMES];
}

export function validWebBufferFrames(value: unknown): value is number {
  return typeof value === "number" && VARIABLE_WEB_BUFFER_FRAMES.some((size) => size === value);
}

export function requestedWebBufferFrames(stored: string | null, variableQuanta: boolean): number {
  if (!variableQuanta) return DEFAULT_WEB_BUFFER_FRAMES;
  const frames = stored === null ? PREFERRED_WEB_BUFFER_FRAMES : Number(stored);
  return validWebBufferFrames(frames) ? frames : PREFERRED_WEB_BUFFER_FRAMES;
}

export function openWebAudio(frames: number, variable: boolean): AudioContext {
  const options: AudioContextOptions & { renderSizeHint?: number } = { latencyHint: "interactive" };
  if (variable) options.renderSizeHint = frames;
  try {
    return new AudioContext(options);
  } catch (error) {
    // A saved size must not prevent startup after switching audio devices.
    if (!variable || !(error instanceof DOMException) || error.name !== "NotSupportedError") throw error;
    return new AudioContext({ latencyHint: "interactive" });
  }
}

type BrowserAudioClock = Pick<AudioContext, "sampleRate" | "baseLatency" | "outputLatency"> & {
  playbackStats?: { readonly underrunEvents: number };
};

export function webAudioTiming(audio: BrowserAudioClock, frames: number) {
  const underruns = audio.playbackStats?.underrunEvents;
  const ms = (seconds: number) => Number.isFinite(seconds) && seconds >= 0 ? seconds * 1000 : undefined;
  return {
    ...(typeof underruns === "number" && Number.isSafeInteger(underruns) && underruns >= 0
      ? { xruns: underruns } : {}),
    block_budget_ms: frames * 1000 / audio.sampleRate,
    base_latency_ms: ms(audio.baseLatency),
    // Some devices report zero before the first output estimate arrives.
    output_latency_ms: audio.outputLatency > 0 ? ms(audio.outputLatency) : undefined,
  };
}
