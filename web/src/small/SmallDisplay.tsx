import { useLayoutEffect, useRef } from "react";
import { type DisplayFrame, writeDisplay } from "./surface";

export function SmallDisplay({ frame }: { frame: DisplayFrame }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useLayoutEffect(() => {
    const ctx = ref.current?.getContext("2d");
    if (!ctx) return;
    const image = ctx.createImageData(frame.width, frame.height);
    writeDisplay(frame, image.data);
    ctx.putImageData(image, 0, 0);
  }, [frame]);
  return <canvas ref={ref} width={frame.width} height={frame.height}
    role="img" aria-label={frame.description} />;
}
