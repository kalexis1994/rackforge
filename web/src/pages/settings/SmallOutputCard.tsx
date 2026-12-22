import { PanelTop } from "lucide-react";
import { ToggleSwitch } from "../../components/ToggleSwitch";
import { smallSources, type SmallSource } from "../../small/outputPreferences";
import type { SmallOutput } from "../../small/useSmallOutput";

export function SmallOutputCard({ output }: { output: SmallOutput }) {
  const { enabled, source, status, change } = output;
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
            <span>Display source</span>
            <select disabled={output.busy} value={source} onChange={event => change({ enabled, source: event.target.value as SmallSource })}>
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
        {enabled && status === "waiting" && <p>For KeyLab, start the SMALL MIDI bridge.</p>}
      </div>
      <ToggleSwitch
        className="typing-keyboard-switch"
        checked={enabled}
        disabled={output.busy}
        label="SMALL output"
        onChange={next => change({ enabled: next, source })}
      />
    </article>
  );
}
