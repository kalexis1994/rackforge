export type Size = { width: number; height: number };
export type PixelFormat = "rgb888" | "rgb565" | "mono";
export type DisplayProfile = Size & { format: PixelFormat };
export type Gesture = "confirm" | "previous" | "next" | "back" | "left" | "right" | "push"
  | "hold_confirm" | "hold_previous" | "hold_next" | "hold_back";

export interface DisplayFrame extends DisplayProfile {
  description: string;
  revision: number;
  animated: boolean;
  enabled: boolean[];
  lights: [number, number, number][];
  keys: string[];
  pixels: string;
}

export const displays = [
  { width: 96, height: 32 },
  { width: 128, height: 64 },
  { width: 160, height: 80 },
  { width: 240, height: 128 },
  { width: 320, height: 240 },
];

export function decodeFrame(data: unknown, size: DisplayProfile): DisplayFrame {
  const frame = data as Partial<DisplayFrame> | null;
  if (!frame || frame.width !== size.width || frame.height !== size.height ||
      (frame.animated !== undefined && typeof frame.animated !== "boolean") ||
      typeof frame.description !== "string" || frame.format !== size.format || typeof frame.pixels !== "string" ||
      typeof frame.revision !== "number" || !Number.isSafeInteger(frame.revision) || frame.revision < 1 ||
      !Array.isArray(frame.enabled) || frame.enabled.length !== 4 || !frame.enabled.every(flag => typeof flag === "boolean") ||
      !Array.isArray(frame.lights) || frame.lights.length !== 4 ||
      !frame.lights.every(rgb => Array.isArray(rgb) && rgb.length === 3 &&
        rgb.every(value => Number.isInteger(value) && value >= 0 && value <= 255)) ||
      !Array.isArray(frame.keys) || frame.keys.length !== 4 ||
      !frame.keys.every(key => typeof key === "string")) {
    throw new Error("Invalid SMALL response");
  }
  const pixels = atob(frame.pixels);
  const count = size.width * size.height;
  const bytes = size.format === "mono" ? size.width * Math.ceil(size.height / 8)
    : count * (size.format === "rgb565" ? 2 : 3);
  if (pixels.length !== bytes) {
    throw new Error("Incomplete LCD frame");
  }
  return { ...size, pixels, animated: frame.animated ?? false, revision: frame.revision, enabled: frame.enabled, lights: frame.lights, description: frame.description, keys: frame.keys };
}

/** Expand transport bytes without recalculating layout or colors in the preview. */
export function writeDisplay(frame: DisplayFrame, out: Uint8ClampedArray) {
  const { width, height, format, pixels } = frame;
  for (let index = 0; index < width * height; ++index) {
    const offset = index * 4;
    if (format === "mono") {
      const y = Math.floor(index / width);
      const page = pixels.charCodeAt((y >> 3) * width + index % width);
      const ink = page & (1 << (y % 8));
      out[offset] = ink ? 13 : 172;
      out[offset + 1] = ink ? 42 : 225;
      out[offset + 2] = ink ? 51 : 231;
    } else if (format === "rgb565") {
      const word = pixels.charCodeAt(index * 2) * 256 + pixels.charCodeAt(index * 2 + 1);
      out[offset] = (word >> 11) * 255 / 31;
      out[offset + 1] = ((word >> 5) & 63) * 255 / 63;
      out[offset + 2] = (word & 31) * 255 / 31;
    } else {
      out[offset] = pixels.charCodeAt(index * 3);
      out[offset + 1] = pixels.charCodeAt(index * 3 + 1);
      out[offset + 2] = pixels.charCodeAt(index * 3 + 2);
    }
    out[offset + 3] = 255;
  }
}

export const shortPress: Gesture[] = ["confirm", "previous", "next", "back"];
export const longPress: Gesture[] = ["hold_confirm", "hold_previous", "hold_next", "hold_back"];

export function keyGesture(key: string, shift: boolean): Gesture | undefined {
  if (/^[1-4]$/.test(key)) return (shift ? longPress : shortPress)[Number(key) - 1];
  switch (key) {
    case "ArrowLeft": case "ArrowUp": return "left";
    case "ArrowRight": case "ArrowDown": return "right";
    case "Enter": return "push";
    case "Escape": return shift ? "hold_back" : "back";
  }
}
