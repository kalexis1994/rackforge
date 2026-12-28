// Node 24+, from the repo root. Pass a disposable Desktop root and Chrome path.
// Serves only the test page, built code and selected test assets on loopback.
import { createServer } from "node:http";
import { spawn } from "node:child_process";
import { readFileSync, readdirSync, mkdtempSync, rmSync } from "node:fs";
import { cpus, tmpdir } from "node:os";
import { join } from "node:path";
import { stripTypeScriptTypes } from "node:module";
import { randomUUID } from "node:crypto";
const [, , root, chrome, runs = "1", mode = "parallel"] = process.argv;
if (
  !root ||
  !chrome ||
  !Number.isInteger(Number(runs)) ||
  Number(runs) < 1 ||
  Number(runs) > 20 ||
  !["parallel", "serial", "paired"].includes(mode)
)
  throw Error(
    "Expected DESKTOP_ROOT CHROME_PATH [1-20] [parallel|serial|paired]",
  );
const assets = process.env.RF_DSP_ASSETS ?? "web/dist/assets";
const bundle = (name) =>
  readFileSync(
    join(
      assets,
      readdirSync(assets).find(
        (x) => x.startsWith(name + "-") && x.endsWith(".js"),
      ),
    ),
  );
const files = new Map();
const piano = "org.rackforge.concert-grand";
const id = "browser." + piano;
const checkpoint = JSON.parse(
  readFileSync(join(root, "data/sessions/live.main.json")),
);
const chain = checkpoint.play_chains.find(
  (c) => c.instrument_id === "desktop." + piano,
);
if (
  !chain ||
  checkpoint.active_instance_id !== chain.instrument_id ||
  checkpoint.selected_sounds[chain.instrument_id] !== "concert-227" ||
  checkpoint.active_mode !== "play" ||
  checkpoint.master_level !== 60 ||
  chain.effects.length !== 1 ||
  !chain.effects[0].enabled ||
  chain.effects[0].program_id !== "sala_calida" ||
  chain.effects[0].plugin_id !== "org.rackforge.rf-reverb"
)
  throw Error("Expected the Concert Grand + Reverb Desktop test session");
const seed = new Map();
seed.set(
  "sessions/live.main.json",
  JSON.stringify({
    schema_version: checkpoint.schema_version,
    session_id: "browser",
    active_mode: "play",
    master_level: checkpoint.master_level,
    master_pan: checkpoint.master_pan,
    active_instance_id: id,
    selected_sounds: { [id]: "concert-227" },
    parameter_links: [],
    play_chains: [{ ...chain, instrument_id: id }],
  }),
);
const resume = "states/live/" + piano + ".rfresume";
seed.set(resume, readFileSync(join(root, "data", resume)));
for (const plugin of [piano, chain.effects[0].plugin_id]) {
  const packages = join(root, "plugin-store/packages", plugin);
  const versions = readdirSync(packages);
  if (versions.length !== 1)
    throw Error("Expected exactly one version of " + plugin);
  const dir = join(packages, versions[0]);
  for (const name of [
    "rackforge-plugin.toml",
    "component.wasm",
    ...["metadata", "branding", "web"].flatMap((d) =>
      readdirSync(join(dir, d), { recursive: true, withFileTypes: true })
        .filter((x) => x.isFile())
        .map(
          (x) =>
            x.parentPath.slice(dir.length + 1).replaceAll("\\", "/") +
            "/" +
            x.name,
        ),
    ),
  ])
    seed.set("plugins/" + plugin + "/" + name, readFileSync(join(dir, name)));
}
const token = "/" + randomUUID() + "/";
files.set(
  "host",
  readFileSync("target/wasm32-wasip1/release/rackforge_browser.wasm"),
);
const worker = bundle("render.worker");
files.set("worker.js", worker);
files.set(
  "pool.js",
  stripTypeScriptTypes(readFileSync("web/src/browser/renderPool.ts", "utf8")),
);
const engine = bundle("engine.worklet").toString();
if (!engine.includes("registerProcessor("))
  throw Error("Missing worklet registration");
files.set(
  "engine.js",
  readFileSync("tools/web-dsp-probe.js", "utf8") +
    "\n" +
    engine
      .replace("registerProcessor(", "probeProcessor(")
      .replaceAll("new WebAssembly.Instance(", "new ProbeInstance("),
);
let index = 0;
for (const bytes of seed.values()) files.set("asset" + index++, bytes);
files.set("", '<script type="module" src="page.js"></script>');
files.set(
  "page.js",
  "const config=" +
    JSON.stringify({ paths: [...seed.keys()], runs: Number(runs), mode }) +
    ";\n" +
    readFileSync("tools/web-dsp-page.js", "utf8"),
);
const profile = mkdtempSync(join(tmpdir(), "rf-dsp-"));
let browser, timer;
function cpuSnapshot() {
  let idle = 0,
    total = 0;
  for (const { times } of cpus()) {
    idle += times.idle;
    total += times.user + times.nice + times.sys + times.irq + times.idle;
  }
  return { idle, total };
}
let previous = cpuSnapshot();
let phaseBusy;
function stop(code) {
  clearTimeout(timer);
  process.exitCode = code;
  server.close();
  browser.kill();
}
const server = createServer((req, res) => {
  if (!req.url.startsWith(token)) {
    res.writeHead(404).end();
    return;
  }
  const key = req.url.slice(token.length);
  if (key === "log" && req.method === "POST") {
    let body = "";
    req.on("data", (b) => (body += b));
    req.on("end", () => {
      res.end();
      const result = JSON.parse(body);
      const current = cpuSnapshot();
      if (
        result.phase &&
        result.policy !== "adaptive" &&
        current.total > previous.total
      ) {
        phaseBusy = Math.round(
          100 *
            (1 -
              (current.idle - previous.idle) /
                (current.total - previous.total)),
        );
      }
      if (result.phase) result.systemBusyPct = phaseBusy;
      if (result.policy !== "original") previous = current;
      console.log(JSON.stringify(result));
      if (result.done) stop(0);
      else if (result.fatal) stop(1);
    });
    return;
  }
  if (!files.has(key)) {
    res.writeHead(404).end();
    return;
  }
  res.writeHead(200, {
    "Cross-Origin-Opener-Policy": "same-origin",
    "Cross-Origin-Embedder-Policy": "require-corp",
    "Content-Type": !key
      ? "text/html"
      : key.endsWith(".js")
        ? "text/javascript"
        : "application/octet-stream",
  });
  res.end(files.get(key));
});
server.listen(0, "127.0.0.1", () => {
  browser = spawn(
    chrome,
    [
      "--headless",
      "--no-first-run",
      "--mute-audio",
      "--disable-background-networking",
      "--autoplay-policy=no-user-gesture-required",
      "--user-data-dir=" + profile,
      "http://127.0.0.1:" + server.address().port + token,
    ],
    { windowsHide: true, stdio: "ignore" },
  );
  timer = setTimeout(() => stop(1), (40 + Number(runs) * 50) * 1000);
  browser.on("exit", () => {
    clearTimeout(timer);
    if (server.listening) {
      process.exitCode = 1;
      server.close();
    }
    try {
      rmSync(profile, { recursive: true, force: true, maxRetries: 3 });
    } catch {
      console.warn("Temporary profile retained", profile);
    }
  });
});
