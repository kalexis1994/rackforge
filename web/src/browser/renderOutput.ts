/** Reuse the interleaved view across callbacks. WASM can grow memory or
 * relocate the render buffer between calls, including during a preset swap. */
export class RenderOutput {
  #view?: Float32Array;

  copy(buffer: ArrayBufferLike, pointer: number, frames: number, channels: number, output: Float32Array[]) {
    const samples = frames * channels;
    let view = this.#view;
    if (!view || view.buffer !== buffer || view.byteOffset !== pointer || view.length !== samples) {
      this.#view = view = new Float32Array(buffer, pointer, samples);
    }
    if (channels === 2 && output.length === 2) {
      const left = output[0], right = output[1];
      for (let i = 0; i < frames; i++) {
        left[i] = view[i * 2];
        right[i] = view[i * 2 + 1];
      }
      return;
    }
    for (let channel = 0; channel < output.length; channel++) {
      const source = Math.min(channel, channels - 1);
      const destination = output[channel];
      for (let i = 0; i < frames; i++) destination[i] = view[i * channels + source];
    }
  }
}
