import { useEffect, useState } from "react";
import { PanelTop } from "lucide-react";
import { SmallDisplay } from "./SmallDisplay";
import { SmallEncoder } from "./SmallEncoder";
import { SmallKeys } from "./SmallKeys";
import { displays, keyGesture, type PixelFormat, type Size } from "./surface";
import { useSmallSurface } from "./useSmallSurface";
import "./small.css";

function DisplaySize({ size, onChange }: { size: Size; onChange: (size: Size) => void }) {
  const [custom, setCustom] = useState(false);
  return <div className="small-size">
    <label>LCD
      <select defaultValue="1" onChange={event => {
        const choice = displays[Number(event.target.value)];
        setCustom(!choice);
        if (choice) onChange(choice);
      }}>
        {displays.map(({width,height}, index) =>
          <option key={width} value={index}>{width} × {height}{index === 1 ? " · KeyLab size" : ""}</option>)}
        <option value="custom">Custom</option>
      </select>
    </label>
    {custom && <form onSubmit={event => {
      event.preventDefault();
      const data = new FormData(event.currentTarget);
      onChange({ width: Number(data.get("width")), height: Number(data.get("height")) });
    }}>
      <input type="number" name="width" aria-label="LCD width" min="64" max="1024" required defaultValue={size.width} />
      ×
      <input type="number" name="height" aria-label="LCD height" min="32" max="512" required defaultValue={size.height} />
      <button>Apply</button>
    </form>}
  </div>;
}

export function SmallPage() {
  const [gallery, setGallery] = useState(false);
  const [size, setSize] = useState(displays[1]);
  const [format, setFormat] = useState<PixelFormat>("rgb888");
  const { frame, offline, send } = useSmallSurface({ ...size, format }, gallery);


  useEffect(() => {
    function handleKey(event: KeyboardEvent) {
      if (event.defaultPrevented || event.metaKey || event.altKey || event.ctrlKey ||
          (event.target instanceof HTMLElement && event.target.closest("input,select,textarea,[contenteditable]"))) return;
      if (event.key === "Enter" && event.target instanceof HTMLButtonElement) return;
      const key = /^Digit[1-4]$/.test(event.code) ? event.code.slice(-1) : event.key;
      const gesture = keyGesture(key, event.shiftKey);
      if (!gesture) return;
      event.preventDefault();
      if (!event.repeat || gesture === "left" || gesture === "right") send(gesture);
    }
    window.addEventListener("keydown", handleKey);
    return () => window.removeEventListener("keydown", handleKey);
  }, [send]);

  return <section className="small-page" aria-label="SMALL controller">
    <div className="small-module">
      <div className="small-head">
        <div className="small-source">
          <h1><PanelTop aria-hidden /> SMALL</h1>
          <div role="group" aria-label="Control source">
            {["Session", "Components"].map((label, index) =>
              <button key={label} aria-pressed={gallery === (index === 1)}
                onClick={event => {
                  setGallery(index === 1);
                  if (event.detail > 0) event.currentTarget.blur();
                }}>{label}</button>)}
          </div>
        </div>
        <div className="small-size">
          <DisplaySize size={size} onChange={setSize} />
          <label>Output
            <select value={format} onChange={event => setFormat(event.target.value as PixelFormat)}>
              <option value="rgb888">Color · RGB888</option>
              <option value="rgb565">Color · RGB565</option>
              <option value="mono">Mono · 1 bit</option>
            </select>
          </label>
        </div>
      </div>
      <div className="small-body">
        <div className="small-bank" style={{ width: `min(100%, 590px, max(168px, ${49 * size.width / size.height}vh))` }}>
          <div className="small-glass" style={{aspectRatio: `${size.width}/${size.height}`}}>
            {frame ? <SmallDisplay frame={frame} /> : <span>{offline ? "Offline" : "Connecting…"}</span>}
          </div>
          <SmallKeys frame={frame} offline={offline} send={send} />
        </div>
        <div className="small-turn">
          <SmallEncoder disabled={!frame || offline} send={send} />
          <span>Turn · Push</span>
        </div>
      </div>
      {gallery && <p className="small-guide">
        Press Back in Studio for all examples. Turn to browse, press to edit. Hold the fourth key to reset.
      </p>}
      <div className="small-foot">
        <span role="status" className={offline ? "is-offline" : ""}>{offline ? "Reconnecting…" : frame ? (gallery ? "Gallery · Local values only" : "Host connected") : "Connecting…"}</span>
        <span>← → Turn · Enter Select · Esc Back · 1–4 Keys · Shift Hold</span>
      </div>
    </div>
  </section>;
}
