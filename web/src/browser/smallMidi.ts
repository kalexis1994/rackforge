import { ConsoleStdout, File, OpenFile, PreopenDirectory, WASI } from "@bjorn3/browser_wasi_shim";
import type { EngineCommand } from "./protocol";

type Endpoint = { name: string | null; state: string; id: string; open?(): Promise<unknown> };
type Input = Endpoint & { onmidimessage: ((e: { data?: Uint8Array }) => void) | null };
type Output = Endpoint & { send(data: Uint8Array): void };
type Midi = [number, number, number];
type Batch = { gestures: number[]; controls: Midi[]; performance: Midi[]; discontinuity: boolean };
type Driver = {
  memory: WebAssembly.Memory;
  rf_small_frame_ptr(): number;
  rf_small_response_ptr(): number;
  rf_small_step(op: number): number;
};
type JSPI = {
  Suspending?: new (fn: (...args: number[]) => Promise<number | void>) => CallableFunction;
  promising?: (fn: Driver["rf_small_step"]) => (op: number) => Promise<number>;
};

export function resolveSmallPair<I extends Endpoint, O extends Endpoint>(
  inputs: Iterable<I>, outputs: Iterable<O>,
) {
  const matches = (p: Endpoint) =>
    p.state === "connected" && p.name?.trim() === "RackForge SMALL MIDI";
  const sources = [...inputs].filter(matches);
  const sinks = [...outputs].filter(matches);
  if (!sources.length && !sinks.length) return null;
  if (sources.length !== 1 || sinks.length !== 1) return "Expected one SMALL MIDI pair";
  return { input: sources[0], output: sinks[0] };
}

let nextFrame = 0;
const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

// One driver instance per physical conversation. JSPI suspends the synchronous
// Rust protocol while Web MIDI delivers the reply, outside the audio thread.
export class SmallMidi {
  private stopped = false;
  private pending?: (data?: Uint8Array) => void;
  private hello?: Uint8Array;
  private frame?: Uint8Array;
  private frameId = 0;
  private dirty = true;

  invalidate() {
    this.dirty = true;
  }
  private held = new Set<number>();
  private sustain = false;
  private bent = false;
  private modulated = false;
  status = "Connecting SMALL MIDI";

  constructor(
    readonly input: Input,
    readonly output: Output,
    private post: (command: EngineCommand) => void,
  ) {}

  acceptFrame(id: number, bytes: Uint8Array) {
    if (id === this.frameId && bytes.length === 1036) this.frame = bytes;
  }

  private midi(data: Midi) {
    const [status, key, value] = data;
    const id = ((status & 15) << 8) | key;
    if ((status & 240) === 144 && value) this.held.add(id);
    else if ([128, 144].includes(status & 240)) this.held.delete(id);
    if (status === 176 && key === 64) this.sustain = value >= 64;
    if (status === 176 && key === 1) this.modulated = value !== 0;
    if (status === 224) this.bent = key !== 0 || value !== 64;
    this.post({ kind: "midi", data, length: 3 });
  }

  private silence() {
    if (this.sustain) this.midi([176, 64, 0]);
    for (const id of this.held) this.midi([128 | (id >> 8), id & 127, 0]);
    if (this.bent) this.midi([224, 0, 64]);
    if (this.modulated) this.midi([176, 1, 0]);
  }

  stop() {
    if (this.stopped) return;
    this.stopped = true;
    this.input.onmidimessage = null;
    this.pending?.();
    this.silence();
    this.post({ kind: "controller_connection", connected: false });
    if (this.hello && this.output.state === "connected") {
      try { this.output.send(this.hello); } catch { /* unplug during release */ }
    }
  }

  private request(bytes: Uint8Array): Promise<Uint8Array | undefined> {
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => this.pending?.(), 900);
      this.pending = (reply) => {
        clearTimeout(timeout);
        this.pending = undefined;
        resolve(reply);
      };
      try { this.output.send(bytes); } catch (e) {
        clearTimeout(timeout);
        this.pending = undefined;
        reject(e);
      }
    });
  }

  async run(bytes: Uint8Array) {
    if (this.stopped) return;
    const { Suspending, promising } = WebAssembly as unknown as JSPI;
    if (!Suspending || !promising) throw new Error("SMALL requires WebAssembly JSPI");
    const wasi = new WASI(["small-midi"], [], [
      new OpenFile(new File([])),
      ConsoleStdout.lineBuffered(console.log),
      ConsoleStdout.lineBuffered(console.warn),
      new PreopenDirectory("/", new Map()),
    ], { debug: false });
    const exchange = new Suspending(async (ptr, len, dest, cap) => {
      if (this.stopped) return 0;
      const tx = new Uint8Array(driver.memory.buffer, ptr, len).slice();
      this.hello ??= tx;
      const reply = await this.request(tx);
      if (!reply || this.stopped || reply.length > cap) return 0;
      new Uint8Array(driver.memory.buffer, dest, cap).set(reply);
      return reply.length;
    });
    const { instance } = await WebAssembly.instantiate(bytes.slice(), {
      wasi_snapshot_preview1: wasi.wasiImport,
      rf_web_midi: { exchange, wait_ms: new Suspending(sleep) },
    });
    if (this.stopped) return;
    const driver = instance.exports as unknown as Driver;
    wasi.initialize(instance as { exports: { memory: WebAssembly.Memory } });
    const invoke = promising(driver.rf_small_step);
    const decoder = new TextDecoder();
    const step = async <T>(op: number): Promise<T> => {
      const length = await invoke(op);
      const text = decoder.decode(new Uint8Array(
        driver.memory.buffer, driver.rf_small_response_ptr(), Math.abs(length),
      ));
      if (length < 0) throw new Error(text);
      return JSON.parse(text);
    };
    // Opening an input implicitly can lose the first reply on Windows.
    await Promise.all([this.input.open?.(), this.output.open?.()]);
    if (this.stopped) return;
    this.input.onmidimessage = ({ data }) => {
      if (data && data[0] === 240 && data[1] === 125 && data[2] === 82 && data[3] === 70)
        this.pending?.(data);
    };
    const { fps } = await step<{ fps: number }>(0);
    if (this.stopped) return;
    let gestures = [0];
    let due = 0;
    let waiting = false;
    let requestedAt = 0;
    let armed = false;
    while (!this.stopped) {
      // Keep scanning switches and controls at the device rate. Only request
      // a new raster from the audio thread when the menu could have changed.
      const now = performance.now();
      if (!waiting && (gestures.length || (this.dirty && now >= due))) {
        this.dirty = false;
        this.frameId = ++nextFrame;
        this.post({ kind: "small_frame", id: this.frameId, gestures });
        gestures = [];
        waiting = true;
        requestedAt = now;
      }
      const frame = this.frame;
      if (waiting && !frame && now > requestedAt + 2000) throw new Error("SMALL display unavailable");
      if (frame) {
        this.frame = undefined;
        waiting = false;
        const ptr = driver.rf_small_frame_ptr();
        new Uint8Array(driver.memory.buffer, ptr, frame.length).set(frame);
      } else if (!armed) {
        await sleep(5);
        continue;
      }
      const pollPanel = !!frame || now >= due;
      if (pollPanel) due = now + 1000 / fps;
      const batch = await step<Batch>(pollPanel ? 1 : 2);
      if (this.stopped) return;
      armed = true;
      this.status = "connected · SMALL active";
      if (batch.discontinuity) this.silence();
      for (const data of batch.performance) this.midi(data);
      for (const data of batch.controls) {
        if (data[0] === 224 || (data[0] === 176 && [1, 64].includes(data[1]))) this.midi(data);
        else {
          this.post({ kind: "controller_midi", data, length: 3 });
          this.invalidate();
        }
      }
      gestures.push(...batch.gestures);
    }
  }
}
