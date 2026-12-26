import { useState } from "react";
import { hostJson } from "../../host";

const views = ["Session", "Live mixer", "Live clips", "Patterns", "Master FX", "Components"];

export function ControllerDisplaySource({ id, initial }: { id: string; initial: string }) {
  const [source, setSource] = useState(initial);
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState(false);

  async function selectView(value: string) {
    setFailed(false);
    setPending(true);
    try {
      setSource(await hostJson<string>(`/api/v1/controllers/${encodeURIComponent(id)}/display-source`, {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(value),
      }));
    } catch {
      setFailed(true);
    } finally {
      setPending(false);
    }
  }

  return (
    <>
      <label className="controller-setting">
        <span><strong>Display source</strong><small> · SMALL</small></span>
        <select value={source} disabled={pending} onChange={event => void selectView(event.target.value)}>
          {views.map(view => <option key={view}>{view}</option>)}
        </select>
      </label>
      {source === "Components" && (
        <p className="controller-status">Demo screens only. Musical inputs and parameter mappings stay live.</p>
      )}
      {failed && <p role="alert">Could not change the controller display.</p>}
    </>
  );
}
