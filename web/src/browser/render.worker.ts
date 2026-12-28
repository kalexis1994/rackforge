/**
 * One audio render worker: the browser's half of parallel_render_v1.
 *
 * Holds an isolated wasm instance per owned unit — the same isolation the
 * native host gets from separate wasmtime instances — and renders those units
 * whenever the worklet publishes a block. The worker sleeps in Atomics.wait
 * between blocks, so an idle pool costs nothing.
 *
 * Stable transfer ranges reuse their views across blocks.
 */

import { ByteView } from "./byteView";
import {
  HEADER,
  poolLayout,
  readPlanEntry,
  unitOwner,
  type PoolLayout,
  type WorkerMessage,
} from "./renderPool";

interface UnitInstance {
  shared: ByteView;
  payload: ByteView;
  mix: ByteView;
  report: ByteView;
  heap: Uint8Array;
  exports: Record<string, unknown>;
  memory: WebAssembly.Memory;
  inputPtr: number;
  outputPtr: number;
  sharedPtr: number;
  dispatchPtr: number;
  unitChannels: number;
  reportPtr: number;
  renderUnit: (
    unit: number,
    payloadBytes: number,
    sharedBytes: number,
    frames: number,
    outputChannels: number,
  ) => number;
}

let control: Int32Array | null = null;
let bytes: Uint8Array | null = null;
let view: DataView | null = null;
let layout: PoolLayout | null = null;
let units: (UnitInstance | null)[] = [];
let dispatchStride = 0;
let mixSlotBytes = 0;
let outputChannels = 0;
let inputChannels = 0;
let workerIndex = 0;
let workerCount = 1;
let epoch = 0;
let reportStride = 0;
let closed = false;
const failedUnits = new Set<number>();

function callable(exports: Record<string, unknown>, name: string): (...a: number[]) => number {
  const candidate = exports[name];
  if (typeof candidate !== "function") {
    throw new Error(`plugin is missing export ${name}`);
  }
  return candidate as (...a: number[]) => number;
}

function buildUnit(
  module: WebAssembly.Module,
  prepare: { sampleRate: number; maximumFrames: number; inputChannels: number; outputChannels: number },
  mixSlotSamples: number,
  state?: ArrayBuffer,
  reports = 0,
): UnitInstance {
  const instance = new WebAssembly.Instance(module, {});
  const exports = instance.exports as Record<string, unknown>;
  const memory = exports.memory;
  if (!(memory instanceof WebAssembly.Memory)) {
    throw new Error("wasm-v1 plugin does not export memory");
  }
  const initialize = callable(exports, "rackforge_initialize");
  if (initialize() < 0) {
    throw new Error("unit instance failed to initialize");
  }
  const prepareCall = callable(exports, "rackforge_prepare");
  const status = prepareCall(
    prepare.sampleRate,
    prepare.maximumFrames,
    prepare.inputChannels,
    prepare.outputChannels,
  );
  if (status < 0) {
    throw new Error(`unit instance failed to prepare (${status})`);
  }
  if (state?.byteLength) {
    const capacity = callable(exports, "rackforge_capacity_transfer_bytes")();
    if (state.byteLength > capacity) throw new Error("worker state exceeds transfer capacity");
    const pointer = callable(exports, "rackforge_transfer_ptr")();
    new Uint8Array(memory.buffer, pointer, state.byteLength).set(new Uint8Array(state));
    if (callable(exports, "rackforge_load_state")(state.byteLength) < 0) {
      throw new Error("worker control state could not be restored");
    }
  }
  // A unit can return forces for the coordinator rather than final stereo
  // audio. Match the runtime's optional-width contract, including old plugins.
  const widthExport = exports.rackforge_parallel_unit_channels;
  const declaredWidth = typeof widthExport === "function" ? widthExport() as number : 0;
  const unitChannels = declaredWidth > 0 ? declaredWidth : prepare.outputChannels;
  if (!Number.isSafeInteger(unitChannels) || unitChannels < 1
    || prepare.maximumFrames * unitChannels > mixSlotSamples) {
    throw new Error("unit output width exceeds its declared mix slot");
  }
  return {
    shared: new ByteView(),
    payload: new ByteView(),
    mix: new ByteView(),
    report: new ByteView(),
    heap: new Uint8Array(memory.buffer),
    exports,
    memory,
    inputPtr: callable(exports, "rackforge_input_ptr")(),
    outputPtr: callable(exports, "rackforge_output_ptr")(),
    sharedPtr: callable(exports, "rackforge_parallel_shared_ptr")(),
    dispatchPtr: callable(exports, "rackforge_parallel_dispatch_ptr")(),
    unitChannels,
    reportPtr: reports > 0 ? callable(exports, "rackforge_parallel_report_ptr")() : 0,
    renderUnit: callable(exports, "rackforge_parallel_render_unit") as UnitInstance["renderUnit"],
  };
}

function renderBlock(seq: number): void {
  if (!control || !bytes || !view || !layout) return;
  const frames = Atomics.load(control, HEADER.FRAMES);
  const active = Atomics.load(control, HEADER.ACTIVE);
  const sharedLen = Atomics.load(control, HEADER.SHARED_LEN);

  for (let slot = 0; slot < active; slot++) {
    const entry = readPlanEntry(view, layout, slot);
    if (unitOwner(entry.unit, workerCount) !== workerIndex) continue;
    const unit = units[entry.unit];
    if (!unit) continue;

    // A rebuilt or superseded block: contribute nothing rather than racing.
    if (Atomics.load(control, HEADER.SEQ) !== seq) return;

    if (unit.heap.buffer !== unit.memory.buffer) unit.heap = new Uint8Array(unit.memory.buffer);
    const memory = unit.heap;
    if (sharedLen > 0) {
      memory.set(
        unit.shared.get(bytes.buffer, layout.sharedOffset, sharedLen),
        unit.sharedPtr,
      );
    }
    if (entry.payloadBytes > 0) {
      const payloadBase = layout.dispatchOffset + entry.unit * dispatchStride;
      memory.set(
        unit.payload.get(bytes.buffer, payloadBase, entry.payloadBytes),
        unit.dispatchPtr + entry.unit * dispatchStride,
      );
    }
    // Instruments run with no input channels; effects would stage input here.
    let status = -1;
    try {
      status = unit.renderUnit(
        entry.unit,
        entry.payloadBytes,
        sharedLen,
        frames,
        outputChannels,
      );
    } catch (error) {
      console.error(`rf-worker ${workerIndex}: render_unit(${entry.unit}) trapped:`, error);
    }
    if (status < 0 && !failedUnits.has(entry.unit)) {
      failedUnits.add(entry.unit);
      console.warn(`rf-worker ${workerIndex}: render_unit(${entry.unit}) status ${status}`);
    }
    if (status >= 0) {
      const samples = frames * unit.unitChannels;
      const mix = unit.mix.get(
        unit.memory.buffer,
        unit.outputPtr,
        samples * 4,
      );
      if (Atomics.load(control, HEADER.SEQ) !== seq) return;
      bytes.set(mix, layout.mixOffset + entry.unit * mixSlotBytes);
      if (reportStride > 0) {
        bytes.set(unit.report.get(unit.memory.buffer, unit.reportPtr + entry.unit * reportStride, reportStride),
          layout.reportOffset + entry.unit * reportStride);
      }
    }
    // A failed unit still counts as done: the worklet zero-fills its slot and
    // the block completes rather than waiting out the whole budget.
    if (Atomics.load(control, HEADER.SEQ) !== seq) return;
    if (status >= 0) Atomics.or(control, HEADER.UNIT_MASK, 1 << entry.unit);
    // The worklet polls DONE. Only SEQ has sleeping waiters.
    Atomics.add(control, HEADER.DONE, 1);
  }
  if (Atomics.load(control, HEADER.SEQ) === seq) {
    Atomics.or(control, HEADER.ACK_MASK, 1 << workerIndex);
  }
}

self.onmessage = (event: MessageEvent<WorkerMessage>) => {
  const message = event.data;
  if (message.kind === "close") {
    closed = true;
    self.close();
    return;
  }
  if (message.kind !== "init") return;

  try {
    const geometry = message.geometry;
    layout = poolLayout(geometry);
    mixSlotBytes = geometry.mixSlotSamples * 4;
    control = new Int32Array(message.buffer, 0, HEADER.WORDS);
    bytes = new Uint8Array(message.buffer);
    view = new DataView(message.buffer);
    dispatchStride = geometry.dispatchStride;
    inputChannels = message.prepare.inputChannels;
    outputChannels = message.prepare.outputChannels;
    workerIndex = message.workerIndex;
    workerCount = message.workerCount;
    epoch = message.epoch;
    reportStride = geometry.reportStride ?? 0;
    void inputChannels;

    const module = new WebAssembly.Module(new Uint8Array(message.component));
    units = new Array(geometry.maxUnits).fill(null);
    for (let unit = 0; unit < geometry.maxUnits; unit++) {
      if (unitOwner(unit, workerCount) === workerIndex) {
        units[unit] = buildUnit(module, message.prepare, geometry.mixSlotSamples, message.state, reportStride);
      }
    }

    // Observe SEQ before advertising readiness: the first commit may arrive
    // between READY and Atomics.wait and must still be rendered.
    let lastSeq = Atomics.load(control, HEADER.SEQ);
    Atomics.or(control, HEADER.READY_MASK, 1 << workerIndex);
    Atomics.notify(control, HEADER.READY_MASK);

    // The block loop. Sleeping on SEQ costs nothing while the instrument is
    // sequential or idle; a notify wakes every worker for the new block. The
    // local binding is what lets the closure keep the non-null narrowing.
    const seqControl = control;
    if (!seqControl) return;
    const run = () => {
      for (;;) {
        if (closed) return;
        if (Atomics.load(seqControl, HEADER.EPOCH) !== epoch) return;
        const wait = Atomics.wait(seqControl, HEADER.SEQ, lastSeq, 250);
        const seq = Atomics.load(seqControl, HEADER.SEQ);
        if (seq !== lastSeq) {
          lastSeq = seq;
          renderBlock(seq);
        } else if (wait === "timed-out") {
          continue;
        }
      }
    };
    run();
  } catch (error) {
    // A worker that cannot build its instances never sets its ready bit, so
    // the pool simply does not come up and the host stays sequential.
    console.error("rackforge render worker failed:", error);
    self.postMessage({ kind: "failed", error: String(error) });
  }
};
