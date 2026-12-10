import { pmClient } from "./bridge";
import { pagePanes } from "./page-panes.js";
import { notifications } from "./notifications.js";

import { terminalIme } from "./terminal-ime.js";

(globalThis as any).pmClientTerminalIme = terminalIme(document, (owner: string, text: string) => {
  pmClient.commitTerminalText(owner, text);
});
const notifier = notifications(window);
(globalThis as any).pmClientNotifications = notifier;
for (const event of ["pointerdown", "keydown"]) {
  document.addEventListener(event, notifier.unlockSound, { capture: true, passive: true });
}

(globalThis as any).pmClientPages = pagePanes(document);
import init from "./pkg/pm_client.js";
import wasmUrl from "./pkg/pm_client_bg.wasm?url";

declare const __WASM_BYTES__: number;

const MEGABYTE = 1024 * 1024;

function showProgress(loaded: number, total: number) {
  const track = document.getElementById("track");
  const fill = document.getElementById("fill");
  const status = document.getElementById("status");
  if (!track || !fill || !status) return;
  track.classList.toggle("unknown", !total);
  if (total) fill.style.width = `${Math.min(100, (loaded / total) * 100)}%`;
  status.textContent = total
    ? `Loading ${(loaded / MEGABYTE).toFixed(1)} of ${(total / MEGABYTE).toFixed(1)} MB`
    : `Loading ${(loaded / MEGABYTE).toFixed(1)} MB`;
}

/** The client's wasm, counted into the progress bar as it streams in. */
async function download(): Promise<Response> {
  const response = await fetch(wasmUrl);
  if (!response.ok || !response.body)
    throw Error(`The client failed to download (${response.status}). Reload to try again.`);
  const length = Number(response.headers.get("content-length")) || 0;
  // A compressed response's length counts compressed bytes, not the ones read.
  const total = __WASM_BYTES__ || (response.headers.get("content-encoding") ? 0 : length);
  let loaded = 0;
  showProgress(loaded, total);
  const counted = response.body.pipeThrough(
    new TransformStream<Uint8Array, Uint8Array>({
      transform(chunk, controller) {
        loaded += chunk.byteLength;
        showProgress(loaded, total);
        controller.enqueue(chunk);
      },
      flush() {
        const status = document.getElementById("status");
        if (status) status.textContent = "Starting…";
      },
    }),
  );
  return new Response(counted, { headers: { "Content-Type": "application/wasm" } });
}

document.addEventListener("keydown", (event) => {
  if (event.target instanceof HTMLCanvasElement && event.key === "Tab")
    event.preventDefault();
});

document.addEventListener("contextmenu", (event) => {
  if (event.target instanceof HTMLCanvasElement) event.preventDefault();
});

try {
  const adapter = navigator.gpu
    ? await navigator.gpu.requestAdapter().catch(() => null)
    : null;
  if (!adapter && !document.createElement("canvas").getContext("webgl2"))
    throw Error(
      "No browser GPU adapter is available. Enable hardware acceleration and reload.",
    );
  await init({ module_or_path: download() });
  const ready = new MutationObserver(() => {
    const canvas = document.querySelector("canvas");
    if (canvas) {
      document.getElementById("loading")?.remove();
      canvas.focus();
      ready.disconnect();
    }
  });
  ready.observe(document.body, { childList: true });
  if (document.querySelector("canvas"))
    document.getElementById("loading")?.remove();
} catch (error) {
  document.getElementById("error")!.textContent = String(error);
  console.error(error);
}
