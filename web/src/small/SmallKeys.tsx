import { useRef, type CSSProperties } from "react";
import { longPress, shortPress, type DisplayFrame, type Gesture } from "./surface";

type KeyBankProps = {
  frame: DisplayFrame | null;
  offline: boolean;
  send: (gesture: Gesture) => void;
};

export function SmallKeys({ frame, offline, send }: KeyBankProps) {
  const downAt = useRef<number[]>([]);
  return <div className="small-buttons" role="group" aria-label="Display keys">
    {(frame?.keys ?? ["OK", "PREV", "NEXT", "BACK"]).map((label, index) => {
      const enabled = frame && !offline && frame.enabled[index];
      const color = frame?.lights[index].join(" ");
      return <button key={index} disabled={!enabled}
        aria-label={enabled ? label : "Unavailable"}
        aria-keyshortcuts={String(index + 1)}
        title={`${index + 1} · ${label}`}
        style={{ "--light": enabled ? `rgb(${color})` : "#596372" } as CSSProperties}
        onPointerDown={() => { downAt.current[index] = performance.now(); }}
        onClick={event => {
          const long = event.shiftKey || (event.detail > 0 && performance.now() - downAt.current[index] >= 650);
          send((long ? longPress : shortPress)[index]);
          if (event.detail > 0) event.currentTarget.blur();
        }}>
        <span className="small-keycap" aria-hidden="true" />
        <span className="small-legend" aria-hidden="true">{label}</span>
      </button>;
    })}
  </div>;
}
