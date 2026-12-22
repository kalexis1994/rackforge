import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { Cable } from "lucide-react";
import type { SmallSource } from "./useSmallSurface";

type LinkStatus = "waiting" | "linked";

interface KeyLabSession {
  source: SmallSource;
  setSource: (source: SmallSource) => void;
  enabled: boolean;
  status: LinkStatus;
  toggle: () => void;
}

const Session = createContext<KeyLabSession | null>(null);

export function useKeyLab() {
  const session = useContext(Session);
  if (!session) throw new Error("Missing KeyLab provider");
  return session;
}

// MIDI Learn runs on the plugin page. Keep the selected surface linked
// across route changes until the user unlinks it or closes the workspace.
export function KeyLabProvider({ children }: { children: ReactNode }) {
  const [source, setSource] = useState<SmallSource>("Session");
  const [enabled, setEnabled] = useState(false);
  const [status, setStatus] = useState<LinkStatus>("waiting");

  useEffect(() => {
    if (!enabled) return;
    let disposed = false;
    let retry = 0;
    let socket: WebSocket | undefined;
    const connect = () => {
      const url = new URL("/api/v1/small/keylab", window.location.href);
      url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
      url.searchParams.set("source", source);
      socket = new WebSocket(url);
      socket.onmessage = ({ data }) => {
        if (!disposed && (data === "waiting" || data === "linked")) setStatus(data);
      };
      socket.onclose = () => {
        if (disposed) return;
        setStatus("waiting");
        retry = window.setTimeout(connect, 1500);
      };
    };
    connect();
    return () => {
      disposed = true;
      window.clearTimeout(retry);
      socket?.close();
    };
  }, [enabled, source]);

  const toggle = () => {
    setStatus("waiting");
    setEnabled(current => !current);
  };
  return <Session.Provider value={{ source, setSource, enabled, status, toggle }}>
    {children}
  </Session.Provider>;
}

export function KeyLabLink() {
  const { enabled, status, toggle } = useKeyLab();
  return <div className="small-keylab">
    <button type="button" aria-pressed={enabled}
      title="Keep this SMALL view connected while using other pages, including MIDI Learn"
      onClick={event => {
        toggle();
        if (event.detail > 0) event.currentTarget.blur();
      }}>
      <Cable size={15} aria-hidden />
      {enabled ? "Unlink KeyLab" : "Link KeyLab"}
    </button>
    {enabled && <span role="status" data-connected={status === "linked"}>
      {status === "linked" ? "KeyLab linked · 128 × 64" : "Waiting for KeyLab…"}
    </span>}
  </div>;
}
