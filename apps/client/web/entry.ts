import { pmClient } from "./bridge";
import { browserGlyph } from "./browser-glyph.js";
import { pagePanes } from "./page-panes.js";
import { notifications } from "./notifications.js";

import { terminalIme } from "./terminal-ime.js";

(globalThis as any).pmClientBrowserGlyph = browserGlyph(document);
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
const WASM_CACHE_NAME = "pm-client-wasm-v1";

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

async function openWasmCache(): Promise<Cache | null> {
  if (typeof caches === "undefined") return null;
  try {
    return await caches.open(WASM_CACHE_NAME);
  } catch {
    return null;
  }
}

async function persistWasmCache(cache: Cache, keyUrl: string, chunks: Uint8Array[]) {
  try {
    const body = new Blob(chunks as BlobPart[], { type: "application/wasm" });
    await cache.put(
      keyUrl,
      new Response(body, { headers: { "Content-Type": "application/wasm" } }),
    );
    const keys = await cache.keys();
    await Promise.all(
      keys
        .filter((request) => request.url !== keyUrl)
        .map((request) => cache.delete(request)),
    );
  } catch {}
}

/** The client's wasm, served from CacheStorage when the content-hashed URL matches or streamed with progress. */
async function download(): Promise<Response> {
  const resolvedUrl = new URL(wasmUrl, location.href).href;
  const cache = await openWasmCache();
  if (cache) {
    try {
      const cached = await cache.match(resolvedUrl);
      if (cached && cached.ok) {
        const fill = document.getElementById("fill");
        const status = document.getElementById("status");
        if (fill) fill.style.width = "100%";
        if (status) status.textContent = "Starting…";
        return cached;
      }
    } catch {}
  }

  const response = await fetch(resolvedUrl);
  if (!response.ok || !response.body)
    throw Error(`The client failed to download (${response.status}). Reload to try again.`);
  const length = Number(response.headers.get("content-length")) || 0;
  // A compressed response's length counts compressed bytes, not the ones read.
  const total = __WASM_BYTES__ || (response.headers.get("content-encoding") ? 0 : length);
  let loaded = 0;
  const chunks: Uint8Array[] = [];
  showProgress(loaded, total);
  const counted = response.body.pipeThrough(
    new TransformStream<Uint8Array, Uint8Array>({
      transform(chunk, controller) {
        loaded += chunk.byteLength;
        if (cache) chunks.push(chunk.slice());
        showProgress(loaded, total);
        controller.enqueue(chunk);
      },
      flush() {
        const status = document.getElementById("status");
        if (status) status.textContent = "Starting…";
        if (cache && chunks.length > 0) {
          void persistWasmCache(cache, resolvedUrl, chunks);
        }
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
