import type { SmallSource } from "./outputPreferences";

export type LinkStatus = "waiting" | "linked";

// The desktop adapter negotiates the controller and owns all frame and input traffic.
export function connectController(source: SmallSource, report: (status: LinkStatus) => void) {
  const url = new URL("/api/v1/small/keylab", window.location.href);
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  url.searchParams.set("source", source);
  let socket: WebSocket | undefined;
  let retry: number | undefined;
  let closed = false;

  function connect() {
    if (closed) return;
    const current = new WebSocket(url);
    socket = current;
    current.onmessage = ({ data }) => {
      if (socket === current && (data === "waiting" || data === "linked")) report(data);
    };
    current.onclose = () => {
      if (socket !== current) return;
      socket = undefined;
      report("waiting");
      retry = window.setTimeout(connect, 1500);
    };
  }

  connect();
  return () => {
    closed = true;
    window.clearTimeout(retry);
    const previous = socket;
    socket = undefined;
    previous?.close();
  };
}
