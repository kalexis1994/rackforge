/** A single reusable range for one transfer slot. Never retain a detached
 * view after a guest grows its memory, or copy padding from a shorter block. */
export class ByteView {
  #bytes?: Uint8Array;

  get(buffer: ArrayBufferLike, offset: number, length: number): Uint8Array {
    const bytes = this.#bytes;
    if (bytes && bytes.buffer === buffer && bytes.byteOffset === offset && bytes.length === length) {
      return bytes;
    }
    return this.#bytes = new Uint8Array(buffer, offset, length);
  }
}
