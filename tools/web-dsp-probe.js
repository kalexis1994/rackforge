// Test-only wrappers. This interval includes dispatch, worker DSP and collection.
let probeClock, dispatchStart, poolMicros;
let probePolicy, header;
const controlsByInstance = new Map();
// Reference collector from abf2e1d8. Both policies share the same workers.
function originalCollect(control, budget) {
  const active = Atomics.load(control, header.ACTIVE);
  const deadline = Date.now() + Math.max(1, budget / 1000);
  let done = Atomics.load(control, header.DONE),
    lap = 0;
  while (done < active) {
    if ((++lap & 1023) === 0 && Date.now() > deadline) {
      Atomics.add(control, header.MISSES, 1);
      break;
    }
    done = Atomics.load(control, header.DONE);
  }
  return done;
}
class ProbeInstance extends WebAssembly.Instance {
  constructor(module, imports) {
    const host = imports?.rackforge_plugin_host;
    if (host) {
      const commit = host.rf_par_commit;
      const collect = host.rf_par_collect;
      host.rf_par_commit = (id) => {
        dispatchStart = Atomics.load(probeClock, 0);
        return commit(id);
      };
      host.rf_par_collect = (id, budget) => {
        const result =
          probePolicy && !Atomics.load(probePolicy, 0)
            ? originalCollect(controlsByInstance.get(id), budget)
            : collect(id, budget);
        poolMicros += Atomics.load(probeClock, 0) - dispatchStart;
        return result;
      };
    }
    super(module, imports);
  }
}

function probeProcessor(name, Engine) {
  registerProcessor(
    name,
    class extends Engine {
      constructor(options) {
        super(options);
        const { clock, samples } = options.processorOptions;
        this.clock = new Int32Array(clock);
        probeClock = this.clock;
        header = options.processorOptions.header;
        if (options.processorOptions.policy) {
          probePolicy = new Int32Array(options.processorOptions.policy);
          this.port.addEventListener("message", ({ data }) => {
            if (data.kind === "pool_attach")
              controlsByInstance.set(
                data.instance,
                new Int32Array(data.buffer, 0, header.WORDS),
              );
          });
        }
        this.samples = new Int32Array(samples);
        this.cursor = 0;
      }
      process(inputs, outputs) {
        poolMicros = 0;
        const start = Atomics.load(this.clock, 0);
        const ok = super.process(inputs, outputs);
        const end = Atomics.load(this.clock, 0);
        let peak = 0;
        for (let c = 0; c < outputs[0].length; c++) {
          const data = outputs[0][c];
          for (let i = 0; i < data.length; i++)
            peak = Math.max(peak, Math.abs(data[i]));
        }
        const i = 4 + this.cursor * 4;
        this.samples[i + 3] = poolMicros;
        this.samples[i] = start;
        this.samples[i + 1] = Atomics.load(this.clock, 1) > start ? start : end;
        this.samples[i + 2] = Number.isFinite(peak)
          ? Math.round(peak * 1e8)
          : -1;
        Atomics.store(this.samples, 0, ++this.cursor);
        return ok;
      }
    },
  );
}
