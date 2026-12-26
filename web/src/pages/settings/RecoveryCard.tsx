import { useCallback, useEffect, useRef, useState } from "react";
import { ArchiveRestore, History } from "lucide-react";
import { hostJson } from "../../host";
import "./recovery.css";

type RecoveryStatus = {
  history: { entries: string[]; minutes: number; pending: string | null };
  busy: boolean;
  error: boolean;
  message: string;
};

type Request =
  | { action: "backup" | "cancel" }
  | { action: "schedule"; minutes: number }
  | { action: "verify" | "restore"; id: string };

function describe(id: string) {
  const [kind, timestamp] = id.split("-");
  const label = kind === "before" ? "Before restore" : kind === "auto" ? "Automatic" : "Manual";
  return label + " · " + new Date(Number(timestamp)).toLocaleString();
}

export function RecoveryCard() {
  const [status, setStatus] = useState<RecoveryStatus>();
  const [error, setError] = useState("");
  const [confirm, setConfirm] = useState("");
  const [sending, setSending] = useState(false);
  const sequence = useRef(0);
  const request = useCallback(async (command?: Request) => {
    const serial = ++sequence.current;
    if (command) setSending(true);
    try {
      const result = await hostJson<RecoveryStatus>("/api/v1/project-recovery", command ? {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(command),
      } : {});
      if (serial === sequence.current) {
        setStatus(result);
        setError("");
        if (command) setConfirm("");
      }
    } catch (cause) {
      if (serial === sequence.current) setError(cause instanceof Error ? cause.message : "Could not read project history.");
    } finally {
      if (command) setSending(false);
    }
  }, []);

  useEffect(() => {
    if (sending) return;
    let stopped = false;
    let timer: number;
    async function refresh() {
      await request();
      if (!stopped) timer = window.setTimeout(refresh, status?.busy ? 500 : 10000);
    }
    void refresh();
    return () => { stopped = true; window.clearTimeout(timer); };
  }, [request, sending, status?.busy]);

  const history = status?.history;
  const busy = sending || status?.busy || !history;
  const pending = history?.pending;
  return (
    <article className="settings-card recovery-card" aria-busy={busy}>
      <div className="settings-icon settings-icon-svg"><ArchiveRestore aria-hidden="true" /></div>
      <div className="settings-copy">
        <span className="card-kicker">Local project</span>
        <h2>Backup & recovery</h2>
        <p>Save sessions, racks, songs, programs, plugin data and controller maps together.
          Keep installed plugins and external sample libraries separately.</p>
      </div>
      <div className="recovery-row">
        <label>Automatic backups
          <select disabled={busy || !!pending} value={history?.minutes ?? 15}
            onChange={event => void request({ action: "schedule", minutes: Number(event.target.value) })}>
            {[0, 5, 15, 30, 60].map(n => <option key={n} value={n}>{n ? "Every " + n + " min" : "Off"}</option>)}
          </select>
        </label>
        <button className="primary-action" disabled={busy || !!pending} onClick={() => void request({ action: "backup" })}>Back up now</button>
      </div>
      <small>Only changed projects are copied automatically. The last three automatic copies are kept. Manual and pre-restore copies stay on disk.</small>
      <div role={error || status?.error ? "alert" : "status"}>
        {error || (busy ? "Working…" : status?.message)}
      </div>
      {pending && <div className="recovery-row recovery-warning">
        <strong>Restart RackForge to restore {describe(pending)}.</strong>
        <button disabled={busy} onClick={() => void request({ action: "cancel" })}>Cancel restore</button>
      </div>}
      <h3><History size={17} aria-hidden="true" /> Backup history</h3>
      {history?.entries.length === 0 && <small>No backups yet.</small>}
      {history?.entries.map(id => (
        <div className="recovery-row" key={id}>
          <strong>{describe(id)}</strong>
          {confirm === id ? <>
            <p>At the next launch this copy will replace the entire project. Current files will be kept in a separate folder.</p>
            <button onClick={() => setConfirm("")}>Cancel</button>
            <button disabled={busy || !!pending} onClick={() => void request({ action: "restore", id })}>Restore on next launch</button>
          </> : <>
            <button disabled={busy} onClick={() => void request({ action: "verify", id })}>Verify</button>
            <button disabled={busy || !!pending} onClick={() => setConfirm(id)}>Restore…</button>
          </>}
        </div>
      ))}
    </article>
  );
}
