/**
 * The RackForge host, running on the page's audio thread.
 *
 * A page cannot share memory with its audio thread unless it is cross-origin
 * isolated, and a site served from GitHub Pages cannot set the headers that
 * would make it so. Rather than split the host in two and try to keep the
 * halves in step, the whole host lives here: session, performance library,
 * plugins and rendering, exactly as they live together in a native RackForge
 * process. The page above it is only a screen, and talks to this thread the
 * way a remote surface talks to an appliance — with control requests.
 */

import { installTextCoding } from "./textCoding";
import { RenderOutput } from "./renderOutput";
import {
  ConsoleStdout,
  Directory,
  File,
  Inode,
  OpenFile,
  PreopenDirectory,
  WASI,
} from "@bjorn3/browser_wasi_shim";
import { ParallelBridge } from "./parallelBridge";
import { PluginHost } from "./pluginHost";
import {
  ENGINE_PROCESSOR,
  engineFailureEvent,
  linkedPackageMutationEvents,
  requestChangesStorage,
  writableStorageFiles,
  type EngineCommand,
  type EngineEvent,
  type PackageMessage,
  type SeedFile,
} from "./protocol";

// Installed before anything else runs: the WASI shim and the engine both
// decode UTF-8, and this scope has no built-in coder.
installTextCoding();

/** Where the host expects its private storage, matching `host::DATA_ROOT`. */
const DATA_ROOT = "rackforge";

interface HostExports {
  memory: WebAssembly.Memory;
  _initialize?: () => void;
  rf_alloc: (length: number) => number;
  rf_free: (pointer: number, length: number) => void;
  rf_open: (sampleRate: number, maximumFrames: number, channels: number) => number;
  rf_request: (pointer: number, length: number) => number;
  rf_response_ptr: () => number;
  rf_push_midi: (
    frame: number,
    status: number,
    data1: number,
    data2: number,
    length: number,
  ) => void;
  rf_small_input: (gesture: number) => void;
  rf_small_frame: () => number;
  rf_controller_connect: () => void;
  rf_controller_disconnect: () => void;
  rf_push_controller_midi: (
    status: number,
    data1: number,
    data2: number,
    length: number,
  ) => void;
  rf_controller_output_pending: () => number;
  rf_controller_output: () => number;
  rf_controller_restore_plan: () => number;
  rf_controller_set_color: (red: number, green: number, blue: number) => void;
  rf_controller_catalog: () => number;
  rf_session_revision: () => number;
  /** Added with persisted live parameters. Optional so a freshly deployed UI
   * can still boot once against a previously cached host module. */
  rf_storage_revision?: () => number;
  rf_render: (frames: number) => number;
  rf_inspect_plugin: (pointer: number, length: number) => number;
  rf_install_plugin: (pointer: number, length: number) => number;
  rf_uninstall_plugin: (pointer: number, length: number) => number;
  rf_set_plugin_active: (pointer: number, length: number) => number;
  rf_import_resource: (pointer: number, length: number) => number;
  rf_resource_status: (pointer: number, length: number) => number;
  rf_plugin_catalog: () => number;
}

/**
 * Control requests that only read. Everything else may have written to
 * storage, so the page is told to file a fresh copy afterwards.
 */
const READ_ONLY_PACKAGE_ACTIONS = new Set(["inspect", "catalog", "resource_status"]);
const PACKAGE_ASSET_MUTATIONS = new Set(["install", "activate", "deactivate", "uninstall"]);

/** Builds the directory tree the host boots against from a flat file list. */
function seedDirectory(files: SeedFile[]): Map<string, Inode> {
  const root = new Map<string, Inode>();
  for (const file of files) {
    const segments = file.path.split("/").filter((segment) => segment.length > 0);
    const name = segments.pop();
    if (!name) {
      continue;
    }
    let directory = root;
    for (const segment of segments) {
      let child = directory.get(segment);
      if (!(child instanceof Directory)) {
        child = new Directory(new Map<string, Inode>());
        directory.set(segment, child);
      }
      directory = (child as Directory).contents;
    }
    directory.set(name, new File(file.bytes));
  }
  return root;
}

/** Mutations whose success must mean their files are already durable. */
function requiresDurableStorage(request: string): boolean {
  try {
    const decoded = JSON.parse(request) as {
      op?: unknown;
      envelope?: { command?: { type?: unknown } };
    };
    return decoded.op === "dispatch" && decoded.envelope?.command?.type === "save_program_draft";
  } catch {
    return false;
  }
}

/** Flattens a directory tree into the path/bytes pairs the page stores. */
function collectFiles(contents: Map<string, Inode>, prefix: string, files: SeedFile[]) {
  for (const [name, inode] of contents) {
    const path = prefix ? `${prefix}/${name}` : name;
    if (inode instanceof Directory) {
      collectFiles(inode.contents, path, files);
    } else if (inode instanceof File) {
      files.push({ path, bytes: inode.data });
    }
  }
}

/**
 * A monotonic clock the host can actually read.
 *
 * The WASI shim answers `clock_time_get` for the monotonic clock out of
 * `performance.now()`, wrapped in a try/catch that reports zero when it
 * throws. An AudioWorkletGlobalScope has no `performance` at all, so it threw
 * on every call and the host's clock stood at zero forever: `Instant::now()`
 * never advanced, no elapsed time was ever measured, and a held button could
 * not age into a gesture. That is why holding BACK did nothing here while it
 * worked on every native host.
 *
 * `currentTime` is the worklet's own clock — seconds since the audio context
 * started, moving one render quantum at a time. Coarser than a stopwatch and
 * far finer than any gesture threshold.
 */
function workletClock(clock: { memory: WebAssembly.Memory | null }) {
  const MONOTONIC = 1;
  return {
    clock_time_get(id: number, _precision: bigint, timePointer: number): number {
      const memory = clock.memory;
      if (!memory) return 28; // EINVAL, before the module is attached.
      const view = new DataView(memory.buffer);
      const nanoseconds =
        id === MONOTONIC
          ? BigInt(Math.round(currentTime * 1e9))
          : BigInt(Date.now()) * 1_000_000n;
      view.setBigUint64(timePointer, nanoseconds, true);
      return 0;
    },
  };
}

class RackForgeEngine extends AudioWorkletProcessor {
  #host: HostExports | null = null;
  /** The root the host reads and writes through WASI. */
  #storage: PreopenDirectory | null = null;
  #pluginHost = new PluginHost();
  #parallel = new ParallelBridge();
  #decoder = new TextDecoder();
  #encoder = new TextEncoder();
  #channels = 2;
  #frames = 128;
  readonly #output = new RenderOutput();
  #ready = false;
  #bootStatus: { ok: boolean; error?: string; warnings: string[] } | null = null;
  #failed = false;
  #sessionRevision = 0;
  #storageRevision = 0;
  #packagedPaths = new Set<string>();

  constructor() {
    super();
    this.port.onmessage = (event: MessageEvent<EngineCommand>) => {
      try {
        this.#handle(event.data);
      } catch (error) {
        this.#reportFailure(event.data, error);
      }
    };
  }

  #handle(command: EngineCommand) {
    switch (command.kind) {
      case "boot":
        this.#boot(
          command.wasm,
          command.files,
          command.packagedPaths,
          command.maximumFrames,
          command.channels,
        );
        break;
      case "request": {
        const response = this.#request(command.request);
        const mutatesStorage = requestChangesStorage(command.request);
        if (mutatesStorage) {
          const files = this.#storageFiles();
          if (files && requiresDurableStorage(command.request)) {
            for (const event of linkedPackageMutationEvents(
              command.id,
              response,
              files,
              false,
            )) {
              this.#post(event);
            }
          } else {
            this.#post({ kind: "response", id: command.id, response });
            if (files) this.#post({ kind: "storage", files });
          }
        } else {
          this.#post({ kind: "response", id: command.id, response });
        }
        this.#parallel.flushRequests();
        this.#publishControllerOutput();
        break;
      }
      case "package":
        {
          const response = this.#package(command.action, command.payload);
          let succeeded = false;
          try {
            succeeded = (JSON.parse(response) as { ok?: boolean }).ok === true;
          } catch {
            // The response itself remains authoritative and will surface the
            // malformed host result. Do not advertise a storage barrier that
            // cannot be tied to a successful package mutation.
          }
          if (!READ_ONLY_PACKAGE_ACTIONS.has(command.action)) {
            const files = this.#storageFiles();
            if (files && succeeded) {
              for (const event of linkedPackageMutationEvents(
                command.id,
                response,
                files,
                PACKAGE_ASSET_MUTATIONS.has(command.action),
              )) {
                this.#post(event);
              }
            } else {
              if (files) this.#post({ kind: "storage", files });
              this.#post({ kind: "response", id: command.id, response });
            }
          } else {
            this.#post({ kind: "response", id: command.id, response });
          }
          this.#parallel.flushRequests();
          this.#publishControllerOutput();
          break;
        }
      case "midi": {
        const [status, data1, data2] = command.data;
        this.#host?.rf_push_midi(0, status, data1, data2, command.length);
        break;
      }
      case "controller_midi": {
        const [status, data1, data2] = command.data;
        this.#host?.rf_push_controller_midi(status, data1, data2, command.length);
        this.#parallel.flushRequests();
        this.#publishControllerOutput();
        this.#publishRevisionIfChanged();
        break;
      }
      case "small_frame": {
        const host = this.#host;
        if (!host) break;
        for (const code of command.gestures) host.rf_small_input(code);
        const ptr = host.rf_small_frame();
        this.#post({
          kind: "small_frame",
          id: command.id,
          bytes: new Uint8Array(host.memory.buffer, ptr, 1036).slice(),
        });
        if (command.gestures.length) {
          this.#parallel.flushRequests();
          this.#publishRevisionIfChanged();
        }
        break;
      }
      case "controller_connection":
        if (command.connected) {
          this.#host?.rf_controller_connect();
        } else {
          this.#host?.rf_controller_disconnect();
        }
        this.#parallel.flushRequests();
        this.#publishControllerOutput();
        break;
      case "controller_setting":
        this.#host?.rf_controller_set_color(...command.color);
        this.#parallel.flushRequests();
        this.#publishControllerOutput();
        break;
      case "controller_catalog":
        this.#post({
          kind: "response",
          id: command.id,
          response: this.#readResponse(this.#host?.rf_controller_catalog() ?? 0),
        });
        break;
      case "pool_attach":
        this.#parallel.adopt(command.instance, command.buffer, command.workerCount, command.epoch);
        break;
      case "pool_unavailable":
        this.#parallel.unavailable(command.instance, command.epoch);
        break;
      case "controller_restore_plan":
        this.#post({
          kind: "response",
          id: command.id,
          response: this.#readResponse(this.#host?.rf_controller_restore_plan() ?? 0),
        });
        break;
    }
  }

  #reportFailure(command: EngineCommand, error: unknown) {
    const message = error instanceof Error ? error.message : String(error);
    const event = engineFailureEvent(command, message);
    if (event) {
      this.#post(event);
      return;
    }
    console.warn(`RackForge MIDI delivery failed: ${message}`);
  }

  #boot(
    wasm: Uint8Array,
    files: SeedFile[],
    packagedPaths: string[],
    maximumFrames: number,
    channels: number,
  ) {
    const storage = new PreopenDirectory(`/${DATA_ROOT}`, seedDirectory(files));
    const wasi = new WASI(
      ["rackforge"],
      [],
      [
        new OpenFile(new File([])),
        ConsoleStdout.lineBuffered((line) => console.log(`[rackforge] ${line}`)),
        ConsoleStdout.lineBuffered((line) => console.warn(`[rackforge] ${line}`)),
        storage,
      ],
      // The shim reads `options.debug` as "undefined means on", so leaving
      // options off entirely traced every path it opened to the console.
      { debug: false },
    );
    this.#storage = storage;
    this.#parallel.configure(
      (request) => this.#post(request),
      (module) => this.#pluginHost.componentBytes(module),
      (instance) => this.#pluginHost.stateBytes(instance),
      (instance, epoch) => this.#post({ kind: "pool_release", instance, epoch }),
    );
    // The clock is replaced before the module can read it; see workletClock.
    const clock = { memory: null as WebAssembly.Memory | null };
    const instance = new WebAssembly.Instance(new WebAssembly.Module(wasm.slice().buffer), {
      wasi_snapshot_preview1: { ...wasi.wasiImport, ...workletClock(clock) },
      rackforge_plugin_host: {
        ...this.#pluginHost.imports,
        ...this.#parallel.imports,
        rf_instance_release: (handle: number) => {
          this.#parallel.release(handle);
          this.#pluginHost.imports.rf_instance_release(handle);
        },
      },
    });
    clock.memory = (instance.exports as unknown as HostExports).memory;
    const exports = instance.exports as unknown as HostExports;
    // A cdylib is a reactor: it initialises rather than running a main.
    wasi.initialize(instance as { exports: { memory: WebAssembly.Memory } });
    this.#pluginHost.attach(exports.memory);
    this.#parallel.attach(exports.memory);
    this.#host = exports;
    this.#packagedPaths = new Set(packagedPaths);
    this.#sessionRevision = exports.rf_session_revision();
    this.#storageRevision = exports.rf_storage_revision?.() ?? 0;
    this.#frames = maximumFrames;
    this.#channels = channels;

    const length = exports.rf_open(sampleRate, maximumFrames, channels);
    const status = JSON.parse(this.#readResponse(length)) as {
      ok: boolean;
      error?: string;
      warnings?: string[];
    };
    if (!status.ok) {
      this.#host = null;
      this.#failed = true;
      this.#post({ kind: "booted", ok: false, error: status.error, warnings: status.warnings ?? [] });
      return;
    }
    this.#bootStatus = { ok: status.ok, error: status.error, warnings: status.warnings ?? [] };
    this.#parallel.flushRequests();
  }

  #request(request: string): string {
    const host = this.#host;
    if (!host) {
      return JSON.stringify({
        status: "error",
        code: "unavailable",
        message: "the RackForge engine is not running",
      });
    }
    const encoded = this.#encoder.encode(request);
    const pointer = host.rf_alloc(encoded.length);
    new Uint8Array(host.memory.buffer, pointer, encoded.length).set(encoded);
    try {
      return this.#readResponse(host.rf_request(pointer, encoded.length));
    } finally {
      host.rf_free(pointer, encoded.length);
    }
  }

  /**
   * Hands one archive to the host, which validates it and — for an install —
   * unpacks it into the plugin store and reloads the session over it.
   */
  #package(action: PackageMessage["action"], payload: Uint8Array): string {
    const host = this.#host;
    if (!host) {
      return JSON.stringify({ ok: false, error: "the RackForge engine is not running" });
    }
    if (action === "catalog") {
      return this.#readResponse(host.rf_plugin_catalog());
    }
    const pointer = host.rf_alloc(payload.length);
    new Uint8Array(host.memory.buffer, pointer, payload.length).set(payload);
    try {
      const call =
        action === "install"
          ? host.rf_install_plugin
          : action === "activate" || action === "deactivate"
            ? host.rf_set_plugin_active
          : action === "uninstall"
            ? host.rf_uninstall_plugin
            : action === "import_resource"
              ? host.rf_import_resource
              : action === "resource_status"
                ? host.rf_resource_status
                : host.rf_inspect_plugin;
      return this.#readResponse(call(pointer, payload.length));
    } finally {
      host.rf_free(pointer, payload.length);
    }
  }

  /** Reports what the host has written, so the page can keep it. */
  #storageFiles(): SeedFile[] | null {
    const storage = this.#storage;
    if (!storage) return null;
    const files: SeedFile[] = [];
    collectFiles(storage.dir.contents, "", files);
    this.#storageRevision = this.#host?.rf_storage_revision?.() ?? this.#storageRevision;
    return writableStorageFiles(files, this.#packagedPaths);
  }

  #publishStorage() {
    const files = this.#storageFiles();
    if (files) this.#post({ kind: "storage", files });
  }

  #publishControllerOutput() {
    const host = this.#host;
    if (!host || host.rf_controller_output_pending() === 0) return;
    const messages = JSON.parse(this.#readResponse(host.rf_controller_output())) as Array<{
      bytes: number[];
      settle_after_ms: number;
    }>;
    if (messages.length > 0) {
      this.#post({ kind: "controller_output", messages });
    }
  }

  #publishRevisionIfChanged() {
    const host = this.#host;
    if (!host) return;
    const revision = host.rf_session_revision();
    if (revision === this.#sessionRevision) return;
    this.#sessionRevision = revision;
    this.#post({ kind: "revision", revision });
  }

  #publishStorageIfChanged() {
    const host = this.#host;
    if (!host?.rf_storage_revision) return;
    const revision = host.rf_storage_revision();
    if (revision === this.#storageRevision) return;
    this.#storageRevision = revision;
    this.#publishStorage();
  }

  #readResponse(length: number): string {
    const host = this.#host;
    if (!host || length <= 0) {
      return "{}";
    }
    const pointer = host.rf_response_ptr();
    return this.#decoder.decode(new Uint8Array(host.memory.buffer, pointer, length));
  }

  #post(event: EngineEvent) {
    this.port.postMessage(event);
  }

  process(_inputs: Float32Array[][], outputs: Float32Array[][]): boolean {
    const output = outputs[0];
    if (!this.#ready && output?.[0]?.length) {
      this.#ready = true;
      this.#post({ kind: "ready", frames: output[0].length });
    }
    const host = this.#host;
    if (!output || output.length === 0) {
      return !this.#failed;
    }
    if (this.#bootStatus && this.#parallel.initialized) {
      this.#post({ kind: "booted", ...this.#bootStatus });
      this.#bootStatus = null;
    }
    if (!host || this.#bootStatus) {
      for (const channel of output) {
        channel.fill(0);
      }
      return !this.#failed;
    }

    const frames = Math.min(output[0].length, this.#frames);
    const pointer = host.rf_render(frames);
    this.#publishStorageIfChanged();
    this.#parallel.flushRequests();
    this.#publishControllerOutput();
    this.#publishRevisionIfChanged();
    if (pointer === 0) {
      for (const channel of output) {
        channel.fill(0);
      }
      return true;
    }
    this.#output.copy(host.memory.buffer, pointer, frames, this.#channels, output);
    return true;
  }
}

registerProcessor(ENGINE_PROCESSOR, RackForgeEngine);
