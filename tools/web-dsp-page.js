import { HEADER, poolLayout, automaticWorkerCount } from "./pool.js";
const log = (obj) =>
  fetch("log", { method: "POST", body: JSON.stringify(obj) });
const fail = (error) => log({ fatal: String(error) });
onerror = (message) => {
  fail(message);
};
onunhandledrejection = (event) => fail(event.reason);
const audio = new AudioContext({
  latencyHint: "interactive",
  renderSizeHint: 64,
});
const bytes = async (url) =>
  new Uint8Array(await (await fetch(url)).arrayBuffer());
const files = await Promise.all(
  config.paths.map(async (path, i) => ({
    path,
    bytes: await bytes("asset" + i),
  })),
);
const wasm = await bytes("host");
await audio.audioWorklet.addModule("engine.js");
const clock = new SharedArrayBuffer(16);
const samples = new SharedArrayBuffer(16 + 16 * 750 * (config.runs * 50 + 40));
const stats = new Int32Array(samples);
const policy = new Int32Array(new SharedArrayBuffer(4));
// AudioWorklet's currentTime advances by whole blocks. Provide a separate
// wall clock for this test only. Word 1 flags discontinuities over 100 us.
const timer = new Worker(
  URL.createObjectURL(
    new Blob(
      [
        `
onmessage = ({data})=>{
  const clock=new Int32Array(data);
  let t=0;
  while(true){
    const now=Math.floor(performance.now()*1000);
    if(now!==t){if(now-t>100)Atomics.store(clock,1,now);Atomics.store(clock,0,now);t=now;}
  }
};`,
      ],
      { type: "text/javascript" },
    ),
  ),
);
timer.postMessage(clock);
const node = new AudioWorkletNode(audio, "rackforge-engine", {
  numberOfInputs: 0,
  numberOfOutputs: 1,
  outputChannelCount: [2],
  processorOptions: {
    clock,
    samples,
    policy: config.mode === "paired" ? policy.buffer : null,
    header: HEADER,
  },
});
const post = (m) => node.port.postMessage(m);
const workers = [],
  controls = [];
const sleep = (ms) => new Promise((r) => setTimeout(r, Math.max(ms, 0)));
let snapshot;
node.onprocessorerror = () => fail("processor error");
node.port.onmessage = async ({ data: r }) => {
  if (r.kind === "ready") {
    if (r.frames !== 64 || audio.sampleRate !== 48000)
      return fail("expected 64 frames at 48kHz");
    post({
      kind: "boot",
      wasm,
      files,
      packagedPaths: config.paths.filter((p) => p.startsWith("plugins/")),
      maximumFrames: r.frames,
      channels: 2,
    });
  } else if (r.kind === "pool_request") {
    const { instance, epoch, geometry } = r;
    if (config.mode === "serial")
      return post({ kind: "pool_unavailable", instance, epoch });
    const buffer = new SharedArrayBuffer(poolLayout(geometry).totalBytes);
    const control = new Int32Array(buffer, 0, HEADER.WORDS);
    control[HEADER.EPOCH] = epoch;
    controls.push(control);
    const workerCount = Math.min(
      automaticWorkerCount(navigator.hardwareConcurrency, false),
      geometry.maxUnits,
    );
    for (let i = 0; i < workerCount; i++) {
      const worker = new Worker("worker.js", { type: "module" });
      worker.onerror = (e) => fail(e.message);
      worker.onmessage = (e) => {
        if (e.data.error) fail(e.data.error);
      };
      worker.postMessage({
        ...r,
        kind: "init",
        buffer,
        workerIndex: i,
        workerCount,
      });
      workers.push(worker);
    }
    post({ kind: "pool_attach", instance, epoch, buffer, workerCount });
  } else if (r.kind === "booted") {
    if (!r.ok) return fail(r.error);
    if (config.mode === "parallel" && !workers.length)
      return fail("no render workers");
    await log({
      warnings: r.warnings,
      workers: workers.length,
      base: audio.baseLatency,
      output: audio.outputLatency,
      frames: 64,
      rate: audio.sampleRate,
    });
    post({
      kind: "request",
      id: 1,
      request: JSON.stringify({ op: "snapshot" }),
    });
  } else if (r.kind === "response" && r.id === 1) {
    snapshot = JSON.parse(r.response).snapshot;
    const program = snapshot?.instances.find(
      (i) => i.instance_id === snapshot.active_instance_id,
    )?.selected_sound_id;
    const fx = snapshot?.play_chains?.[0]?.effects[0];
    await log({
      active: snapshot?.active_instance_id,
      master: snapshot?.master_level,
      mode: snapshot?.active_mode,
      fx,
      program,
    });
    if (
      program !== "concert-227" ||
      !fx?.enabled ||
      fx.program_id !== "sala_calida"
    )
      return fail("wrong presets");
    if (
      !snapshot ||
      snapshot.master_level !== 60 ||
      snapshot.active_mode !== "play" ||
      !snapshot.active_instance_id.endsWith("concert-grand")
    )
      return fail("session mismatch");
    await sleep(3000);
    await play();
  }
};
node.connect(audio.destination);
await audio.resume();
function mark() {
  const sum = (k) => controls.reduce((n, c) => n + Atomics.load(c, k), 0);
  return [
    Atomics.load(stats, 0),
    sum(HEADER.BLOCKS),
    sum(HEADER.MISSES),
    sum(HEADER.DEFERRED),
  ];
}
async function play() {
  const midi = (status, key, value) =>
    post({ kind: "midi", data: [status, key, value], length: 3 });
  for (let run = 1; run <= config.runs; run++) {
    for (const [phase, voices, steps] of [
      ["idle", 0, 8],
      ["chords", 4, 24],
      ["sustain", 8, 24],
      ["dense", 12, 24],
    ]) {
      const paired = config.mode === "paired";
      const ranges = [];
      const start = performance.now();
      for (let i = 0; i < steps; i++) {
        if (paired || i === 0) {
          const poll = paired ? (run + i) % 2 : 1;
          Atomics.store(policy, 0, poll);
          ranges.push({ poll, a: mark() });
        }
        const root = [36, 41, 38, 43, 40, 45, 39, 42][i % 8];
        const keys = [0, 7, 12, 16, 19, 23, 26, 28, 31, 35, 38, 40]
          .slice(0, voices)
          .map((n) => n + root);
        if (voices && i % 4 === 0) {
          midi(176, 64, 0);
          if (voices > 4) midi(176, 64, 127);
        }
        for (const key of keys) midi(144, key, 48 + ((key + i) % 30));
        await sleep(start + i * 500 + 360 - performance.now());
        for (const key of keys) midi(128, key, 0);
        post({
          kind: "request",
          id: 2,
          request: JSON.stringify({ op: "output_meter" }),
        });
        await sleep(start + (i + 1) * 500 - performance.now());
      }
      if (voices) midi(176, 64, 0);
      const last = mark();
      for (const poll of paired ? [0, 1] : [1]) {
        const counts = [0, 0, 0, 0];
        const times = [];
        const poolTimes = [];
        let peak = 0,
          stale = 0;
        for (let j = 0; j < ranges.length; j++) {
          if (ranges[j].poll !== poll) continue;
          const a = ranges[j].a;
          const b = ranges[j + 1]?.a ?? last;
          for (let k = 0; k < 4; k++) counts[k] += b[k] - a[k];
          for (let i = a[0]; i < b[0]; i++) {
            const t = stats[5 + i * 4] - stats[4 + i * 4],
              p = stats[6 + i * 4];
            if (p < 0 || !Number.isFinite(t))
              throw Error("invalid audio or timing");
            peak = Math.max(peak, p);
            if (t <= 0) stale++;
            else {
              times.push(t);
              const elapsed = stats[7 + i * 4];
              if (elapsed > 0) poolTimes.push(elapsed);
            }
          }
        }
        times.sort((x, y) => x - y);
        poolTimes.sort((x, y) => x - y);
        if (config.mode !== "serial" && times.length && !poolTimes.length)
          throw Error("no timed worker dispatches");
        const n = times.length;
        await log({
          run,
          phase,
          ...(paired ? { policy: poll ? "adaptive" : "original" } : {}),
          notes: (voices * steps) / (paired ? 2 : 1),
          blocks: n + stale,
          pool: counts[1],
          misses: counts[2],
          deferred: counts[3],
          peak: peak / 1e8,
          stale,
          poolTimed: poolTimes.length,
          poolP99: poolTimes[Math.floor(0.99 * poolTimes.length)] ?? 0,
          poolMax: poolTimes.at(-1) ?? 0,
          avg: Math.round(times.reduce((x, y) => x + y, 0) / n),
          p99: times[Math.floor(0.99 * n)],
          max: times.at(-1),
          over: times.filter((t) => t > 1333).length,
        });
        if (!n || (voices && !peak) || peak >= 1e8)
          throw Error("missing timing, silent or clipped phase");
        if (config.mode !== "serial" && !counts[1])
          throw Error("worker pool inactive");
      }
    }
    await sleep(2500);
  }
  await audio.close();
  timer.terminate();
  workers.forEach((w) => w.terminate());
  await log({ done: true });
}
