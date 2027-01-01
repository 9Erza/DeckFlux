// Written by DeckFlux. Remove it in DeckFlux's settings (AI tools).
// Tells DeckFlux on this computer whether OpenCode works or waits for you.
const running = new Set()
const asking = new Set()

function send(phase) {
  fetch("http://127.0.0.1:__PORT__/event", {
    method: "POST",
    headers: { "x-deckflux-token": "__TOKEN__" },
    body: JSON.stringify({ tool: "opencode", phase }),
    signal: AbortSignal.timeout(500),
  }).catch(() => {})
}

function seen({ type, data }) {
  if (type === "session.execution.started") running.add(data.sessionID)
  else if (type.startsWith("session.execution.")) {
    running.delete(data.sessionID)
    for (const ask of asking) if (ask.startsWith(data.sessionID + " ")) asking.delete(ask)
  } else if (type === "permission.asked") asking.add(data.sessionID + " " + data.id)
  else if (type === "permission.replied") asking.delete(data.sessionID + " " + data.requestID)
  else if (type === "form.created") asking.add(data.form.sessionID + " " + data.form.id)
  else if (type === "form.replied" || type === "form.cancelled") asking.delete(data.sessionID + " " + data.id)
  else return
  // A subagent that ends leaves the others working.
  const interrupted = type === "session.execution.interrupted"
  send(asking.size ? "waiting" : running.size ? "working" : interrupted ? "idle" : "done")
}

export default {
  id: "deckflux",
  async setup(ctx) {
    const stop = new AbortController()
    void (async () => {
      for await (const event of ctx.event.subscribe({ signal: stop.signal })) seen(event)
    })().catch(() => {})
    return () => stop.abort()
  },
}
