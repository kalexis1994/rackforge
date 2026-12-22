import { PanelTop } from "lucide-react";
import { ToggleSwitch } from "../../components/ToggleSwitch";
import { smallSources, type SmallSource } from "../../small/outputPreferences";
import type { SmallOutput } from "../../small/useSmallOutput";

export function SmallOutputCard({ output }: { output: SmallOutput }) {
  const { enabled, source, transport, controller, destinations, status, change } = output;
  const selected = controller ? destinations.find(item => item.id === controller)
    : destinations.length === 1 ? destinations[0] : undefined;
  const destination = transport === "emulator" ? "emulator" : controller ? "package:" + controller : "usb";
  function selectDestination(value: string) {
    if (value === "emulator") change({ enabled, source, transport: "emulator" });
    else if (value === "usb") change({ enabled, source, transport: "usb" });
    else change({ enabled, source, transport: "usb", controller: value.slice("package:".length) });
  }
  const connection = !enabled ? "Off" : status === "linked" ? "Connected" : "Waiting for controller…";
  return (
    <article className="settings-card">
      <div className="settings-icon settings-icon-svg">
        <PanelTop aria-hidden="true" />
      </div>
      <div className="settings-copy">
        <span className="card-kicker">Controller display</span>
        <h2>SMALL</h2>
        <p>Send a RackForge view to the controller display. Use its buttons and encoder to navigate.</p>
        <div className="host-audio-form">
          <label>
            <span>Destination</span>
            <select disabled={output.busy} value={destination} onChange={event => selectDestination(event.target.value)}>
              <option value="usb">Automatic (controller)</option>
              {controller && !selected && <option value={destination} disabled>{controller} (unavailable)</option>}
              {destinations.map(item => <option key={item.id} value={"package:" + item.id}>{item.name}</option>)}
              <option value="emulator">Local emulator</option>
            </select>
            {transport === "usb" && selected && (
              <small>{selected.display.width} × {selected.display.height} · {selected.display.format === "mono_pages" ? "Monochrome" : "Color"} · Up to {selected.display.max_fps} FPS</small>
            )}
          </label>
          <label>
            <span>Display source</span>
            <select disabled={output.busy} value={source} onChange={event => change({ enabled, transport, controller, source: event.target.value as SmallSource })}>
              {smallSources.map(name => <option key={name} value={name}>{name}</option>)}
            </select>
            {source === "Components" && <small>Demo controls only. Your session stays unchanged.</small>}
          </label>
        </div>
        <dl className="settings-values">
          <div>
            <dt>Connection</dt>
            <dd role="status">{connection}</dd>
          </div>
        </dl>
        {output.warning && <p role="alert">{output.warning}</p>}
        {enabled && status === "waiting" && (
          <p>{transport === "usb"
            ? !controller && destinations.length > 1
              ? "Select a controller to use its display."
              : "Connect the controller and enable its SMALL driver. Desktop reconnects automatically."
            : "Start the local SMALL emulator. Desktop reconnects automatically."}</p>
        )}
      </div>
      <ToggleSwitch
        className="typing-keyboard-switch"
        checked={enabled}
        disabled={output.busy}
        label="SMALL output"
        onChange={next => change({ enabled: next, source, transport, controller })}
      />
    </article>
  );
}
