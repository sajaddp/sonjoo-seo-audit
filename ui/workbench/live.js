import { api } from './core.js';

export const RETENTION_MS = 15 * 60 * 1000;

const listeners = new Set();
let state = null;
let source;
let polling;
let reconnect;
let requesting = false;
let revision = 0;

export function announceRun(run) {
  if (state?.runId && run?.runId) {
    if (state.runId === run.runId && state.status !== 'running' && run.status === 'running') return;
    if (state.runId !== run.runId && state.startedAt > run.startedAt) return;
  }
  state = run?.runId ? run : null;
  revision++;
  for (const listener of listeners) listener(state);
}

async function poll() {
  if (requesting || document.hidden || !listeners.size) return;
  requesting = true;
  const requestedRevision = revision;
  try {
    const { run } = await api('/api/runs/current');
    if (requestedRevision !== revision) return;
    if (run) announceRun(run);
    else if (state?.status === 'running') {
      try {
        const latest = await api(`/api/runs/${encodeURIComponent(state.runId)}`);
        if (requestedRevision === revision) announceRun(latest);
      } catch (error) {
        if (error.status === 404 && requestedRevision === revision) announceRun(null);
      }
    }
  } catch {
    // The next poll can restore an interrupted connection.
  } finally {
    requesting = false;
  }
}

function disconnect() {
  source?.close();
  source = undefined;
  clearInterval(polling);
  polling = undefined;
  clearTimeout(reconnect);
}

function connect() {
  if (document.hidden || !listeners.size || source) return;
  polling ??= setInterval(() => { if (!source || source.readyState !== EventSource.OPEN) poll(); }, 1800);
  if (!window.EventSource) {
    poll();
    return;
  }
  const connection = new EventSource('/api/events');
  source = connection;
  const receive = (event) => {
    if (source !== connection) return;
    const run = JSON.parse(event.data);
    announceRun(run);
  };
  connection.addEventListener('snapshot', receive);
  connection.addEventListener('state', receive);
  connection.onerror = () => {
    if (source !== connection) return;
    poll();
    if (connection.readyState === EventSource.CLOSED) {
      source = undefined;
      clearTimeout(reconnect);
      reconnect = setTimeout(connect, 5000);
    }
  };
}

export function subscribeRun(listener) {
  listeners.add(listener);
  listener(state);
  connect();
  return () => {
    listeners.delete(listener);
    if (!listeners.size) disconnect();
  };
}

document.addEventListener('visibilitychange', () => { if (document.hidden) disconnect(); else connect(); });
window.addEventListener('pagehide', disconnect);
window.addEventListener('pageshow', connect);
