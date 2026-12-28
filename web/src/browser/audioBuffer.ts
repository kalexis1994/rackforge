/** Web Audio's historical render quantum, and the sizes offered by browsers
 * that expose variable render quanta. A hint may still be ignored by the UA. */
export const DEFAULT_WEB_BUFFER_FRAMES = 128;
export const PREFERRED_WEB_BUFFER_FRAMES = 256;
export const VARIABLE_WEB_BUFFER_FRAMES = [64, 128, 256, 512] as const;
export const WEB_BUFFER_STORAGE_KEY = "rackforge.web.audio.buffer_frames";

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

export function webAudioTiming(audio: Pick<AudioContext, "sampleRate" | "baseLatency" | "outputLatency">, frames: number) {
  const ms = (seconds: number) => Number.isFinite(seconds) && seconds >= 0 ? seconds * 1000 : undefined;
  return {
    block_budget_ms: frames * 1000 / audio.sampleRate,
    base_latency_ms: ms(audio.baseLatency),
    // Some devices report zero before the first output estimate arrives.
    output_latency_ms: audio.outputLatency > 0 ? ms(audio.outputLatency) : undefined,
  };
}
