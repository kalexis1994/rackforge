import { useRef, useState } from "react";
import { ChevronLeft, ChevronRight } from "lucide-react";
import type { Gesture } from "./surface";

export function SmallEncoder({ send, disabled }: { disabled: boolean; send: (gesture: Gesture) => void }) {
  const [angle, setAngle] = useState(0);
  const drag = useRef<{ start: number; steps: number } | null>(null);
  const turned = useRef(false);
  const rotate = (step: number) => {
    send(step > 0 ? "right" : "left");
    setAngle(current => current + step * 15);
  };
  return <div className="small-encoder">
    <button disabled={disabled} onClick={() => rotate(-1)} aria-label="Turn left"><ChevronLeft /></button>
    <button disabled={disabled} className="small-dial" aria-label="Press encoder" title="Drag or scroll to turn. Click to select."
      onWheel={event => {
        if (!disabled && event.deltaY) rotate(-Math.sign(event.deltaY));
      }}
      onPointerDown={event => {
        if (disabled) return;
        turned.current = false;
        event.currentTarget.setPointerCapture(event.pointerId);
        drag.current = { start: event.clientX - event.clientY, steps: 0 };
      }}
      onPointerMove={event => {
        const motion = drag.current;
        if (disabled || !motion) return;
        const next = Math.trunc((event.clientX - event.clientY - motion.start) / 14);
        const delta = next - motion.steps;
        if (!delta) return;
        turned.current = true;
        for (let step = 0; step < Math.min(Math.abs(delta), 12); step++) rotate(Math.sign(delta));
        motion.steps = next;
      }}
      onLostPointerCapture={() => { drag.current = null; }}
      onClick={event => { if (!turned.current || event.detail === 0) send("push"); }}>
      <span style={{ transform: `rotate(${angle}deg)` }} />
    </button>
    <button disabled={disabled} onClick={() => rotate(1)} aria-label="Turn right"><ChevronRight /></button>
  </div>;
}
