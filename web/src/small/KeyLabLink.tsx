import { useEffect, useState } from "react";
import { Cable } from "lucide-react";
import type { SmallSource } from "./useSmallSurface";

type LinkStatus = "waiting" | "linked";

export function KeyLabLink({ source }: { source: SmallSource }) {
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

  return <div className="small-keylab">
    <button type="button" aria-pressed={enabled}
      title="Send the selected SMALL view to Custom Rust in the KeyLab emulator"
      onClick={event => {
        setStatus("waiting");
        setEnabled(!enabled);
        if (event.detail > 0) event.currentTarget.blur();
      }}>
      <Cable size={15} aria-hidden />
      {enabled ? "Unlink KeyLab" : "Link KeyLab"}
    </button>
    {enabled && <span role="status" data-connected={status === "linked"}>
      {status === "linked" ? "Emulator linked · 128 × 64" : "Waiting for Custom Rust…"}
    </span>}
  </div>;
}
