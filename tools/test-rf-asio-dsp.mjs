// Run against a disposable RackForge Desktop library, using the local UI port.
import { once } from "node:events";
import { setTimeout as sleep } from "node:timers/promises";
const port = Number(process.argv[2]);
if (!Number.isInteger(port) || port < 1024 || port > 65535)
  throw Error("Expected a Desktop loopback port");
const settings = await (
  await fetch("http://127.0.0.1:" + port + "/api/v1/host/audio")
).json();
if (!settings.runtime_status.startsWith("ASIO · RF-ASIO ·"))
  throw Error("RF-ASIO is not running");
const ws = new WebSocket("ws://127.0.0.1:" + port + "/ws/v1/session");
const client_id = "rf.dsp." + Date.now();
const send = (payload) => ws.send(JSON.stringify(payload));
const midi = (status, data1, data2) =>
  send({ op: "virtual_midi", client_id, message: { status, data1, data2 } });
const pedal = (value) => midi(176, 64, value);
let snapshot,
  health,
  peak = 0,
  accepted = 0,
  capture;
const errors = [];
ws.onmessage = (e) => {
  const r = JSON.parse(e.data);
  if (r.snapshot) snapshot = r.snapshot;
  if (r.health) health = r.health;
  if (r.meter) peak = Math.max(peak, r.meter.left_peak, r.meter.right_peak);
  if (r.status === "virtual_midi_accepted") accepted++;
  if (r.status === "error") errors.push(r.message);
  if (r.status === "output_capture_saved") capture = r;
};
await once(ws, "open");
const poll = async () => {
  const old = health;
  send({ op: "audio_health" });
  send({ op: "output_meter" });
  for (let i = 0; i < 100 && old === health; i++) await sleep(10);
  if (old === health) throw Error("Missing health reply");
  return health;
};
const counters = [
  "overruns",
  "stream_errors",
  "late_callbacks",
  "silenced_blocks",
  "driver_overloads",
  "driver_resyncs",
  "driver_skipped_buffers",
  "midi_dropped",
  "midi_late_queue",
];
const active = new Set();
const release = () => {
  for (const key of active) midi(128, key, 0);
  active.clear();
};
try {
  await poll();
  if (
    !snapshot ||
    snapshot.master_level > 100 ||
    snapshot.active_mode !== "play"
  )
    throw Error("Use PLAY and master <= 100/1000");
  console.log(
    JSON.stringify({
      settings: settings.runtime_status,
      instance: snapshot.active_instance_id,
      master: snapshot.master_level,
    }),
  );
  const chordTones = [0, 7, 12, 16, 19, 23, 26, 28, 31, 35, 38, 40];
  for (const [phase, voices, steps] of [
    ["idle", 0, 8],
    ["chords", 4, 24],
    ["sustain", 8, 24],
    ["dense", 12, 24],
  ]) {
    const first = await poll(),
      baseline = accepted;
    const loads = [],
      peaks = [];
    peak = 0;
    const start = performance.now();
    for (let i = 0; i < steps; i++) {
      if (voices) {
        if (i % 4 === 0) {
          pedal(0);
          if (voices > 4) pedal(127);
        }
        const root = [36, 41, 38, 43, 40, 45, 39, 42][i % 8];
        for (const interval of chordTones.slice(0, voices)) {
          const key = root + interval;
          midi(144, key, 48 + ((key + i) % 30));
          active.add(key);
        }
      }
      await sleep(Math.max(0, start + i * 500 + 360 - performance.now()));
      release();
      const h = await poll();
      loads.push(h.load_percent);
      peaks.push(h.peak_percent);
      await sleep(Math.max(0, start + (i + 1) * 500 - performance.now()));
    }
    if (voices) pedal(0);
    const last = await poll();
    const delta = Object.fromEntries(
      counters.map((k) => [k, last[k] - first[k]]),
    );
    console.log(
      JSON.stringify({
        phase,
        frames: last.block_frames,
        seconds: (performance.now() - start) / 1000,
        notes: voices * steps,
        accepted: accepted - baseline,
        peak,
        load: loads.reduce((a, b) => a + b, 0) / loads.length,
        peakLoad: Math.max(...peaks),
        ...delta,
        errors: errors.slice(0, 2),
      }),
    );
    if (
      voices &&
      (accepted - baseline < voices * steps * 2 ||
        !(peak > 1e-8) ||
        errors.length)
    )
      throw Error("Check audio path");
  }
  send({ op: "save_output_capture" });
  for (let i = 0; i < 100 && !capture; i++) await sleep(25);
  console.log(JSON.stringify({ capture, errors: errors.slice(0, 3) }));
  if (!capture) throw Error("Missing output capture");
} finally {
  release();
  pedal(0);
  send({ op: "release_virtual_midi", client_id });
  ws.close();
}
