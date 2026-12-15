import {
  authenticatedRequest,
  controllerBaseUrl,
  controllerRequest,
  needsSetup,
  restoreAccount,
} from "./controller-session.js";
import { openShare } from "./share.js";
import { shrinkIconImage } from "../../../web/src/views/BucketIconEditor";
import { GhosttyTerminalCore } from "../../../web/src/ws/ghostty/core";
import { OscObserver } from "../../../web/src/ws/ghostty/oscObserver";
import { ghosttyKeyboardCodes } from "../../../web/src/ws/ghostty/keyCodes";
import compatibility from "../../../crates/pm-protocol/ghostty-snapshot-compatibility?raw";

type HistoryCursor = { snapshotId: string; cursor: number; steps: number; hasMore: boolean };
function historyCursor(value: unknown): HistoryCursor {
  const h = value as HistoryCursor;
  if (!h || typeof h.snapshotId !== "string" || !Number.isSafeInteger(h.cursor) || h.cursor < 0 || !Number.isSafeInteger(h.steps) || h.steps < 0 || typeof h.hasMore !== "boolean")
    throw Error("Invalid terminal history metadata");
  return h;
}
const RECONNECT_MS = 1000;
const SYNC_TIMEOUT_MS = 200;
const HISTORY_REQUEST_TIMEOUT_MS = 15_000;
const REPLAY_LIMIT = 64 * 1024 * 1024;
const encoder = new TextEncoder();
const theme = {
  foreground: { r: 232, g: 235, b: 241 },
  background: { r: 21, g: 23, b: 28 },
  cursor: { r: 129, g: 213, b: 185 },
};
const ACCESS_TOKEN_MARGIN_MS = 30_000;
type Connection = {
  origin: URL;
  token: string;
  expires: number;
  socket: WebSocket | null;
  closed: boolean;
  tokenPending: Promise<string> | null;
};
let connection: Connection | null = null;
const terminals = new Map<
  number,
  {
    core: GhosttyTerminalCore | null;
    socket: WebSocket | null;
    generation: number;
    viewer: number;
    request: number;
    closed: boolean;
    callback: (kind: string, value: unknown) => void;
    requested?: { cols: number; rows: number };
    acknowledged?: { cols: number; rows: number };
    syncTimer?: ReturnType<typeof setTimeout>;
    online?: boolean;
    history?: HistoryCursor;
    presented?: { cols: number; rows: number };
    pending?: { cols: number; rows: number; claim?: number };
    fullFrame?: boolean;
  }
>();

/** A viewer's newest claim outlives its socket, because the controller ignores a claim no newer than one it acknowledged. */
const viewerClaims = new Map<number, number>();
function nextClaim(viewer: number) {
  const claim = (viewerClaims.get(viewer) ?? 0) + 1;
  viewerClaims.set(viewer, claim);
  return claim;
}

async function token(c: Connection) {
  if (c.closed) throw Error("Disconnected");
  if (c.token && c.expires > Date.now() + ACCESS_TOKEN_MARGIN_MS) return c.token;
  if (c.tokenPending) return c.tokenPending;
  c.tokenPending = (async () => {
    const response = await fetch(new URL("api/web/token", c.origin), {
      method: "POST",
      credentials: "include",
    });
    if (!response.ok)
      throw Object.assign(Error(`Authentication failed (${response.status})`), { status: response.status });
    const value = await response.json();
    c.token = value.accessToken;
    c.expires = value.expiresAtUnixMs;
    return c.token;
  })();
  const pending = c.tokenPending;
  try {
    return await pending;
  } finally {
    c.tokenPending = null;
  }
}
async function ticket(path: string, body?: unknown) {
  const c = connection;
  if (!c) throw Error("Disconnected");
  const response = await authenticatedRequest(c, token, new URL(path, c.origin), {
    method: "POST",
    credentials: "include",
    headers: { "Content-Type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  if (!response.ok)
    throw Error(`Controller refused request (${response.status})`);
  return response.json();
}
function socketUrl(path: string, params: Record<string, string>) {
  if (!connection) throw Error("Disconnected");
  const url = new URL(path, connection.origin);
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  for (const [k, v] of Object.entries(params)) url.searchParams.set(k, v);
  return url.href;
}
function header(tag: number, generation: number, extra = 0) {
  const bytes = new Uint8Array(9 + extra);
  bytes[0] = tag;
  new DataView(bytes.buffer).setBigUint64(1, BigInt(generation), true);
  return bytes;
}
function send(id: number, data: Uint8Array) {
  const t = terminals.get(id);
  if (t?.socket?.readyState === WebSocket.OPEN) t.socket.send(data);
}
function input(id: number, data: Uint8Array, submit: boolean) {
  const t = terminals.get(id);
  if (!t || !data.length) return;
  const bytes = header(submit ? 4 : 2, t.generation, data.length);
  bytes.set(data, 9);
  send(id, bytes);
}

function settleTerminal(id: number, grid: { cols: number; rows: number; claim?: number }) {
  const t = terminals.get(id);
  if (!t) return;
  t.pending = grid;
  t.history = undefined;
  send(id, header(6, t.generation));
}
function sameGrid(a: { cols: number; rows: number } | undefined, b: { cols: number; rows: number }) {
  return a?.cols === b.cols && a.rows === b.rows;
}
const THEME_MAX_BYTES = 64 * 1024;
const OPENAPI_MAX_BYTES = 4 * 1024 * 1024;
function chooseTextFile(maxBytes:number,accept:string,tooLarge:string):Promise<{text:string;name:string}|null> {
    return new Promise((resolve,reject)=>{
      const input=document.createElement("input");input.type="file";input.hidden=true;input.accept=accept;
      input.addEventListener("cancel",()=>{input.remove();resolve(null)},{once:true});
      input.addEventListener("change",async()=>{
        const file=input.files?.[0];input.remove();
        if(!file){resolve(null);return;}
        try {if(file.size>maxBytes)throw Error(tooLarge);resolve({text:await file.text(),name:file.name});}catch(error){reject(error);}
      },{once:true});
      document.body.append(input);
      try{input.click()}catch(error){input.remove();reject(error)}
    });
}
function coreFrame(core: GhosttyTerminalCore, full = false) {
    const s = core.snapshot();
    return {
      cols: s.cols,
      rows: s.rows,
      foreground: s.foreground,
      background: s.background,
      cursor_color: s.cursor,
      cursor: s.cursorVisible
        ? {
            x: s.cursorX,
            y: s.cursorY,
            shape:
              ["Bar", "Block", "Underline", "HollowBlock"][s.cursorStyle] ||
              "Block",
            blinking: s.cursorBlinking,
          }
        : null,
      updates: (full ? s.rowData.map((_, y) => y) : [...s.dirtyRows]).map((y) => ({
        y,
        continuation: s.rowData[y].isWrapContinuation,
        wraps: s.rowData[y].wrapsToNext,
        cells: s.rowData[y].cells.map((c) => ({
          text: c.text,
          fg: c.foreground,
          bg: c.background,
          has_bg:
            c.background.r !== s.background.r ||
            c.background.g !== s.background.g ||
            c.background.b !== s.background.b,
          flags:
            (c.bold ? 1 : 0) |
            (c.italic ? 2 : 0) |
            (c.invisible ? 32 : 0) |
            (c.strikethrough ? 64 : 0) |
            (c.overline ? 128 : 0) |
            (c.underline ? 256 : 0),
          selected: c.selected,
          wide: c.wide === 1,
        })),
      })),
    };
}
let terminalText: ((owner: string, text: string) => void) | undefined;

export const pmClient = {
  setTerminalTextHandler(handler: (owner: string, text: string) => void) {
    terminalText = handler;
  },
  commitTerminalText(owner: string, text: string) {
    terminalText?.(owner, text);
  },
  usesCommandKey: () => /Mac|iPhone|iPad|iPod/.test(navigator.platform),
  chooseTerminalTheme():Promise<{text:string;name:string}|null> {return chooseTextFile(THEME_MAX_BYTES,"","theme exceeds the 64 KiB import limit");},
  async chooseOpenAPISchema():Promise<string|null> {const file=await chooseTextFile(OPENAPI_MAX_BYTES,".json,application/json","OpenAPI file exceeds 4 MiB");return file?.text??null;},
  exportJson(json: string, name: string): void {
    const url=URL.createObjectURL(new Blob([json],{type:"application/json"}));
    const link=document.createElement("a");link.href=url;link.download=name;
    document.body.append(link);link.click();link.remove();setTimeout(()=>URL.revokeObjectURL(url),0);
  },
  chooseBucketImage(): Promise<string | null> {
    return new Promise((resolve, reject) => {
      const input = document.createElement("input");
      input.type = "file";
      input.accept = "image/png,image/jpeg,image/webp,image/gif,image/svg+xml";
      input.hidden = true;
      input.addEventListener("cancel", () => {
        input.remove();
        resolve(null);
      }, { once: true });
      input.addEventListener("change", async () => {
        const file = input.files?.[0];
        input.remove();
        if (!file) {
          resolve(null);
          return;
        }
        try {
          resolve(await shrinkIconImage(file));
        } catch (error) {
          reject(error);
        }
      }, { once: true });
      document.body.append(input);
      try {
        input.click();
      } catch (error) {
        input.remove();
        reject(error);
      }
    });
  },
  async decodeReviewImage(encoded:string,contentType:string){
    const binary=atob(encoded);
    const bytes=Uint8Array.from(binary,character=>character.charCodeAt(0));
    const blob=new Blob([bytes],{type:contentType});
    let bitmap:ImageBitmap|HTMLImageElement|undefined;
    let objectUrl:string|undefined;
    try {
      try { bitmap=await createImageBitmap(blob); }
      catch {
        objectUrl=URL.createObjectURL(blob);
        const image=new Image();image.src=objectUrl;await image.decode();bitmap=image;
      }
      const width=bitmap instanceof HTMLImageElement?bitmap.naturalWidth:bitmap.width;
      const height=bitmap instanceof HTMLImageElement?bitmap.naturalHeight:bitmap.height;
      if(!width||!height||width>16384||height>16384||width*height*4>128*1024*1024)throw Error("Image exceeds the 16384-pixel side or 128 MB decoded-image limit.");
      const canvas=document.createElement("canvas");canvas.width=width;canvas.height=height;
      const context=canvas.getContext("2d");if(!context)throw Error("Image decoding is unavailable.");
      context.drawImage(bitmap,0,0);
      const pixels=new Uint8Array(context.getImageData(0,0,width,height).data.buffer);
      canvas.width=0;canvas.height=0;
      return {width,height,pixels};
    } finally { if(bitmap instanceof ImageBitmap)bitmap.close();if(objectUrl)URL.revokeObjectURL(objectUrl); }
  },
  openShare(id: string, destination: string) {
    const current = connection;
    return openShare(
      () => window.open("", "_blank"),
      async () => {
        const response = await pmClient.controllerRequest("POST", `api/forwards/${id}/token`, "");
        if (connection !== current) throw Error("Controller connection changed");
        return response;
      },
      destination,
    );
  },
  async controllerRequest(method:string,path:string,body:string){
    const c = connection;
    if (!c) throw Error("Disconnected");
    const url = new URL(path, c.origin);
    if (url.origin !== c.origin.origin) throw Error("Invalid controller request");
    const init: RequestInit = {
      method,
      credentials: "include",
      signal: /\/api\/terminals\/\d+\/history$/.test(url.pathname)
        ? AbortSignal.timeout(HISTORY_REQUEST_TIMEOUT_MS)
        : undefined,
      headers: body ? { "Content-Type": "application/json" } : undefined,
      body: body || undefined,
    };
    const response = await controllerRequest(c, token, url, path, init);
    if(response.ok && url.pathname.match(/\/api\/reviews\/\d+\/file$/)) {
      const bytes=new Uint8Array(await response.arrayBuffer());
      const chunkSize=8192;
      let binary="";
      for(let offset=0;offset<bytes.length;offset+=chunkSize)binary+=String.fromCharCode(...bytes.subarray(offset,offset+chunkSize));
      return {bytes:btoa(binary),content_type:response.headers.get("content-type"),snapshot:response.headers.get("x-review-snapshot")};
    }
    const text=await response.text();
    if (response.ok && method === "GET" && /\/api\/connection-calls\/[^/]+\/arguments$/.test(url.pathname)) {
      return { text, disposition: response.headers.get("content-disposition") };
    }
    if(response.ok && /\/api\/sessions\/\d+\/panes\/[^/]+\/output$/.test(url.pathname)) return text;
    let value:unknown=null;if(text){try{value=JSON.parse(text)}catch{value=text}}
    if(!response.ok){const error=Object.assign(new Error((value as any)?.error||`Controller refused request (${response.status})`),{status:response.status,detail:(value as any)?.detail??null});throw error;}
    if(url.pathname.match(/\/api\/reviews\/\d+\/diff$/))return {text,snapshot:response.headers.get("x-review-snapshot"),live:response.headers.get("x-review-live")};
    return value;
  },
  async connectController(
    address: string,
    username: string,
    password: string,
    setup: boolean,
    restore: boolean,
    subscribe: Uint8Array,
    callback: (kind: string, value: unknown) => void,
  ) {
    this.disconnectController();
    const origin = new URL(address.trim());
    if (!origin.pathname.endsWith("/")) origin.pathname += "/";
    const expectedBase = controllerBaseUrl(location.href);
    if (
      !["http:", "https:"].includes(origin.protocol) ||
      origin.pathname !== expectedBase.pathname ||
      origin.username ||
      origin.password ||
      origin.search ||
      origin.hash
    )
      throw Error("Use a controller origin without a path");
    if (origin.origin !== location.origin)
      throw Error(
        "In the browser, serve through the controller origin using the development proxy.",
      );
    const c = (connection = {
      origin,
      token: "",
      expires: 0,
      tokenPending: null,
      socket: null,
      closed: false,
    });
    if (restore) {
      const account = await restoreAccount(origin, () => token(c));
      if (c.closed) return;
      if (!account) {
        const required = await needsSetup(origin);
        if (c.closed) return;
        this.disconnectController();
        callback(required ? "setup" : "signed-out", null);
        return;
      }
      callback("account", account);
    } else {
      const response = await fetch(new URL(setup ? "api/setup" : "api/login", origin), {
        method: "POST",
        credentials: "include",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ username, password }),
      });
      if (c.closed) return;
      if (!response.ok) {
        const detail = await response.json().catch(() => null);
        throw Error(detail?.error || (setup
          ? "The controller refused account setup"
          : "The controller refused the username or password"));
      }
    }
    password = "";
    const attach = async () => {
      if (c.closed) return;
      try {
        const { ticket: value } = await ticket("api/ws/ticket");
        if (c.closed) return;
        const ws = new WebSocket(socketUrl("ws", { ticket: value }));
        ws.binaryType = "arraybuffer";
        c.socket = ws;
        ws.onopen = () => {
          ws.send(subscribe);
          callback("connected", null);
        };
        ws.onmessage = (e) => {
          if (e.data instanceof ArrayBuffer)
            callback("control", new Uint8Array(e.data));
        };
        ws.onerror = () => {};
        ws.onclose = () => {
          if (!c.closed) {
            callback("status", "Connection lost. Reconnecting…");
            setTimeout(attach, RECONNECT_MS);
          }
        };
      } catch (error) {
        callback("status", String(error));
        if (!c.closed) setTimeout(attach, RECONNECT_MS);
      }
    };
    await attach();
  },
  disconnectController() {
    if (connection) {
      connection.closed = true;
      connection.socket?.close();
      connection = null;
    }
    for (const id of [...terminals.keys()]) this.closeTerminal(id);
  },
  controlCommand(bytes: Uint8Array): boolean {
    if (connection?.socket?.readyState !== WebSocket.OPEN) return false;
    try {
      connection.socket.send(bytes);
      return true;
    } catch {
      return false;
    }
  },
  async terminalUrl(id: number, generation: number, viewer: number) {
    const { ticket: value } = await ticket(
      `api/terminals/${id}/attach-ticket`,
      { generation },
    );
    return socketUrl(`ws/terminal/${id}`, {
      generation: String(generation),
      viewer: String(viewer),
      paged: "true",
      ghostty: compatibility.trim(),
      ticket: value,
    });
  },
  openTerminal(
    id: number,
    address: string,
    generation: number,
    viewer: number,
    cols: number,
    rows: number,
    callback: (kind: string, value: unknown) => void,
  ) {
    this.closeTerminal(id);
    const t = {
      core: null,
      socket: null,
      generation,
      viewer,
      request: nextClaim(viewer),
      closed: false,
      callback,
      requested: { cols, rows },
    } as NonNullable<ReturnType<typeof terminals.get>>;
    terminals.set(id, t);
    void (async () => {
      try {
        const core = await GhosttyTerminalCore.create(
          cols,
          rows,
          8,
          18,
          theme,
          (data) => input(id, encoder.encode(data), false),
          { maxScrollbackBytes: 4 * 1024 * 1024 },
        );
        if (t.closed) {
          core.dispose();
          return;
        }
        t.core = core;
        const url = new URL(address);
        url.searchParams.set("claim", String(t.request));
        const opening = t.requested ?? { cols, rows };
        url.searchParams.set("cols", String(opening.cols));
        url.searchParams.set("rows", String(opening.rows));
        const ws = (t.socket = new WebSocket(url, "pm-terminal-v1"));
        ws.binaryType = "arraybuffer";
        ws.onopen = () => {
          if (!t.closed && t.requested && !sameGrid(opening, t.requested)) pmClient.claimTerminal(id, t.requested.cols, t.requested.rows);
        };
        const osc = new OscObserver((payload) => {
          if (payload.startsWith("52;")) {
            const split = payload.indexOf(";", 3);
            const data = payload.slice(split + 1);
            if (split >= 0 && data !== "?") {
              try {
                const bytes = Uint8Array.from(atob(data), (c) =>
                  c.charCodeAt(0),
                );
                callback("clipboard", new TextDecoder().decode(bytes));
              } catch {}
            }
          }
        });
        let chunks: Uint8Array[] = [];
        let replayBytes = 0;
        let ghostty = false;
        let pendingHistory: HistoryCursor | undefined;
        ws.onmessage = (e) => {
          if (t.closed) return;
          try {
            if (typeof e.data === "string") {
              const control = JSON.parse(e.data);
              if (control.type === "terminal-history") pendingHistory = historyCursor(control.history);
              return;
            }
            if (!(e.data instanceof ArrayBuffer)) return;
            const bytes = new Uint8Array(e.data),
              v = new DataView(e.data);
            if (
              bytes.length < 9 ||
              Number(v.getBigUint64(1, true)) !== generation
            )
              return;
            if (bytes[0] === 1 && bytes.length >= 10) {
              const flags = bytes[9],
                data = bytes.subarray(10);
              if (flags & 1) {
                if (flags & 2) {
                  chunks = [];
                  replayBytes = 0;
                  ghostty = false;
                }
                ghostty ||= !!(flags & 16);
                replayBytes += data.length;
                if (replayBytes > REPLAY_LIMIT)
                  throw Error("Terminal replay exceeds the limit");
                chunks.push(data);
                if (flags & 4) {
                  const replay = new Uint8Array(replayBytes);
                  let offset = 0;
                  for (const chunk of chunks) {
                    replay.set(chunk, offset);
                    offset += chunk.length;
                  }
                  if (ghostty) core.restoreSnapshot(replay, pendingHistory?.steps);
                  else core.resetAndWrite(replay);
                  const history = ghostty ? pendingHistory : undefined;
                  pendingHistory = undefined;
                  core.setTheme(theme);
                  chunks = [];
                  replayBytes = 0;
                  const snapshot = core.snapshot();
                  const expected = t.pending ?? t.acknowledged;
                  t.fullFrame = true;
                  if (expected && !sameGrid(expected, snapshot)) {
                    t.history = undefined;
                    send(id, header(6, generation));
                    return;
                  }
                  t.presented = { cols: snapshot.cols, rows: snapshot.rows };
                  t.pending = undefined;
                  t.history = history;
                  t.online = true;
                  if (history) callback("replay", { data: replay, history });
                  callback("online", null);
                  callback("changed", null);
                }
              } else {
                osc.write(data);
                if (!t.pending) core.write(data);
                if (t.pending) {
                  clearTimeout(t.syncTimer);
                  t.syncTimer = undefined;
                } else if (!core.isSynchronizedOutput()) {
                  clearTimeout(t.syncTimer);
                  t.syncTimer = undefined;
                  callback("changed", null);
                } else if (!t.syncTimer) {
                  t.syncTimer = setTimeout(() => {
                    t.syncTimer = undefined;
                    if (!t.closed) {
                      core.endSynchronizedOutput();
                      callback("changed", null);
                    }
                  }, SYNC_TIMEOUT_MS);
                }
              }
              const ack = header(5, generation, 4);
              new DataView(ack.buffer).setUint32(9, data.length, true);
              send(id, ack);
            } else if (bytes[0] === 3 && bytes.length === 13) {
              const cols = v.getUint16(9, true),
                rows = v.getUint16(11, true);
              t.acknowledged = { cols, rows };
              if (t.presented && t.pending?.claim === undefined && !sameGrid(t.pending ?? t.presented, { cols, rows })) settleTerminal(id, { cols, rows });
              callback("size", { cols, rows });
              callback("changed", null);
            } else if (bytes[0] === 7 && bytes.length === 37) {
              const cols = v.getUint16(33, true),
                rows = v.getUint16(35, true);
              const local = Number(v.getBigUint64(17, true)) === viewer;
              t.acknowledged = { cols, rows };
              const acknowledged = Number(v.getBigUint64(25, true));
              if (!local && t.pending?.claim !== undefined && acknowledged >= t.pending.claim) settleTerminal(id, { cols, rows });
              callback("owner", { local, cols, rows });
              callback("changed", null);
            }
          } catch (error) {
            callback("closed", String(error));
            ws.close();
          }
        };
        ws.onerror = () => {};
        ws.onclose = (e) => {
          if (!t.closed)
            callback("closed", e.reason || `Terminal disconnected (${e.code})`);
        };
      } catch (error) {
        if (!t.closed) callback("closed", String(error));
      }
    })();
  },
  closeTerminal(id: number) {
    const t = terminals.get(id);
    if (t) {
      t.closed = true;
      clearTimeout(t.syncTimer);
      t.socket?.close();
      t.core?.dispose();
      terminals.delete(id);
    }
  },
  async decodeTerminalPreview(data: Uint8Array, steps: number, previewTheme: typeof theme) {
    const core = await GhosttyTerminalCore.create(2, 2, 8, 18, previewTheme, () => {}, { maxScrollbackBytes: 4 * 1024 * 1024 });
    try {
      core.restoreSnapshot(data, steps);
      core.setTheme(previewTheme);
      const update = coreFrame(core, true);
      return { ...update, cells: update.updates.flatMap(row => row.cells), dirty_rows: update.updates.map(row => row.y) };
    } finally { core.dispose(); }
  },
  terminalHistory(id: number) { return terminals.get(id)?.history ?? null; },
  appendTerminalHistory(id: number, expectedValue: unknown, nextValue: unknown, bytes: Uint8Array) {
    const t = terminals.get(id);
    const expected = historyCursor(expectedValue), next = historyCursor(nextValue);
    const current = t?.history;
    if (!t?.core || !current || current.snapshotId !== expected.snapshotId || current.cursor !== expected.cursor || current.steps !== expected.steps || current.hasMore !== expected.hasMore) return false;
    if (!current.hasMore || next.snapshotId !== current.snapshotId || next.cursor !== current.cursor + next.steps || (!next.steps && next.hasMore))
      throw Error("History page does not follow the current cursor");
    try { t.core.appendHistory(bytes, next.steps); }
    catch (error) { t.history = undefined; throw error; }
    t.history = next;
    t.callback("changed", null);
    return true;
  },
  terminalInput: input,
  claimTerminal(id: number, cols: number, rows: number) {
    const t = terminals.get(id);
    if (!t) return;
    t.requested = { cols, rows };
    const bytes = header(8, t.generation, 12),
      v = new DataView(bytes.buffer);
    t.request = nextClaim(t.viewer);
    v.setBigUint64(9, BigInt(t.request), true);
    v.setUint16(17, cols, true);
    v.setUint16(19, rows, true);
    const pending = !!t.pending || !sameGrid(t.presented, { cols, rows });
    send(id, bytes);
    if (pending) settleTerminal(id, { cols, rows, claim: t.request });
  },
  inspect() {
    return [...terminals.entries()].map(([id, t]) => ({
      id,
      requested: t.requested,
      acknowledged: t.acknowledged,
      online: !!t.online,
      presented: t.presented,
      pending: t.pending,
    }));
  },
  frame(id: number) {
    const terminal = terminals.get(id);
    if (!terminal?.core || !terminal.online || terminal.pending) return null;
    const frame = coreFrame(terminal.core, terminal.fullFrame);
    terminal.fullFrame = false;
    return frame;
  },
  terminalAction(id: number, action: string, data: any) {
    const core = terminals.get(id)?.core;
    if (!core) return null;
    switch (action) {
      case "setTheme":
        core.setTheme(data);
        return null;
      case "clearSelection":
        core.clearSelection();
        return null;
      case "selectionText":
        return core.selectionText();
      case "selectWord":
        return core.selectWord(data[0], data[1]) !== null;
      case "selectLine":
        return core.selectLine(data[0], data[1]) !== null;
      case "hyperlinkAt":
        return core.hyperlinkAt(data[0], data[1]);
      case "isMouseTracking":
        return core.isMouseTracking();
      case "isAlternateScreen":
        return core.isAlternateScreen();
      case "scrollbarState":
        return core.scrollbarState();
      case "screenPoint": {
        const p = core.viewportPointToScreen(data[0], data[1]);
        return p ? [p.x, p.y] : data;
      }
      case "select":
        core.setSelection(
          { x: data[0], y: data[1], tag: 2 },
          { x: data[2], y: data[3], tag: 2 },
        );
        return null;
      case "scroll":
        core.scroll(data);
        return null;
      case "encodePaste":
        return core.encodePaste(data);
      case "key": {
        const code = ghosttyKeyboardCodes[data[0]] || "Unidentified";
        const text = data[4];
        return core.encodeKey(
          new KeyboardEvent("keydown", {
            code,
            key: text || code.replace(/^Key/, "").replace(/^Digit/, ""),
            shiftKey: !!(data[1] & 1),
            ctrlKey: !!(data[1] & 2),
            altKey: !!(data[1] & 4),
            metaKey: !!(data[1] & 8),
            repeat: !!data[3],
          }),
        );
      }
      case "mouse":
        return core.encodeMouse({
          action: ["press", "release", "motion"][data[0]] as any,
          button: data[1] < 0 ? null : data[1],
          x: data[2],
          y: data[3],
          mods: data[4],
          screenWidth: data[5],
          screenHeight: data[6],
          cellWidth: data[7],
          cellHeight: data[8],
          paddingLeft: data[9],
          paddingRight: data[9],
          paddingTop: data[9],
          paddingBottom: data[9],
          // Motion carries the held button, so a drag is motion with a button.
          anyButtonPressed: data[0] === 0 || (data[0] === 2 && data[1] >= 0),
        });
      default:
        return null;
    }
  },
};
(globalThis as any).pmClient = pmClient;
