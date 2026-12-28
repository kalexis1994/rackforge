// Test-only wrapper around the built worklet. No messages or allocations per block.
function probeProcessor(name, Engine) {
  registerProcessor(
    name,
    class extends Engine {
      constructor(options) {
        super(options);
        const { clock, samples } = options.processorOptions;
        this.clock = new Int32Array(clock);
        this.samples = new Int32Array(samples);
        this.cursor = 0;
      }
      process(inputs, outputs) {
        const start = Atomics.load(this.clock, 0);
        const ok = super.process(inputs, outputs);
        const end = Atomics.load(this.clock, 0);
        let peak = 0;
        for (let c = 0; c < outputs[0].length; c++) {
          const data = outputs[0][c];
          for (let i = 0; i < data.length; i++)
            peak = Math.max(peak, Math.abs(data[i]));
        }
        const i = 4 + this.cursor * 3;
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
