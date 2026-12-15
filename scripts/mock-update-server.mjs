#!/usr/bin/env node
// Local Ed25519-signed release server for testing controller and native client
// updates without touching the production key or uploading anything upstream.
//
// Usage:
//   ./scripts/mock-update-server.mjs [--port 8787] [--key-dir /tmp/pm-mock-update]
//                                    [--controller-version 0.11.5]
//                                    [--client-version 0.2.0]
//                                    [--client-zip /path/to/Puppet-Master.zip]
//                                    [--client-dmg /path/to/Puppet-Master.dmg]
//                                    [--slow-ms 0]

import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, sign as signEd25519 } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import http from "node:http";
import { join } from "node:path";

function parseArg(flag, fallback = null) {
  const idx = process.argv.indexOf(flag);
  return idx === -1 ? fallback : (process.argv[idx + 1] ?? fallback);
}

const port = Number(parseArg("--port", "8787"));
const host = parseArg("--host", "127.0.0.1");
const keyDir = parseArg("--key-dir", "/tmp/pm-mock-update");
const controllerVersion = parseArg("--controller-version", "0.11.5");
const controllerDevVersion = parseArg("--controller-dev-version", "0.11.6-dev.1");
const clientVersion = parseArg("--client-version", "0.2.0");
const clientDevVersion = parseArg("--client-dev-version", "0.2.1-dev.1");
const clientZipPath = parseArg("--client-zip", null);
const clientDmgPath = parseArg("--client-dmg", null);
const slowMs = Number(parseArg("--slow-ms", "0"));
const startedAtIso = new Date().toISOString();

mkdirSync(keyDir, { recursive: true });
const privPath = join(keyDir, "test-release-key.pem");
const pubPath = join(keyDir, "test-release-pubkey.txt");

let privateKey;
let publicKeyBase64;

if (existsSync(privPath) && existsSync(pubPath)) {
  privateKey = createPrivateKey(readFileSync(privPath, "utf8"));
  publicKeyBase64 = readFileSync(pubPath, "utf8").trim();
} else {
  const pair = generateKeyPairSync("ed25519", {
    privateKeyEncoding: { type: "pkcs8", format: "pem" },
    publicKeyEncoding: { type: "spki", format: "pem" },
  });
  writeFileSync(privPath, pair.privateKey, { mode: 0o600 });
  const jwk = createPublicKey(pair.publicKey).export({ format: "jwk" });
  publicKeyBase64 = Buffer.from(jwk.x, "base64url").toString("base64");
  writeFileSync(pubPath, `${publicKeyBase64}\n`);
  privateKey = createPrivateKey(pair.privateKey);
}

function signBytes(buf) {
  return `${signEd25519(null, buf, privateKey).toString("base64")}\n`;
}

function sha256(buf) {
  return createHash("sha256").update(buf).digest("hex");
}

function loadZipPayload(label) {
  if (clientZipPath && existsSync(clientZipPath)) {
    const bytes = readFileSync(clientZipPath);
    return { bytes, sizeBytes: statSync(clientZipPath).size, real: true };
  }
  const placeholder = Buffer.from(`simulated-client-zip:${label}\n`, "utf8");
  return { bytes: placeholder, sizeBytes: 18_432_000, real: false };
}

function loadDmgPayload(label) {
  if (clientDmgPath && existsSync(clientDmgPath)) {
    return readFileSync(clientDmgPath);
  }
  return Buffer.from(`simulated-client-dmg:${label}\n`, "utf8");
}

function buildResponses() {
  const nowIso = startedAtIso;
  const controllerManifest = {
    version: controllerVersion,
    protocolVersion: 27,
    publishedAt: nowIso,
    notes:
      "- **Curated release notes** ship inside signed `release.json` manifests.\n" +
      "- **Multi-release history** shows every skipped version newer than what you run.\n" +
      "- Topbar keeps the running version visible beside the amber `Update` button.",
    recentNotes: [
      {
        version: controllerVersion,
        publishedAt: nowIso,
        notes:
          "- **Curated release notes** ship inside signed `release.json` manifests.\n" +
          "- **Multi-release history** shows every skipped version newer than what you run.\n" +
          "- Topbar keeps the running version visible beside the amber `Update` button.",
      },
      {
        version: "0.11.4",
        publishedAt: "2026-12-12T18:00:00Z",
        notes:
          "- **Model profiles** show one account and one model name.\n" +
          "- Periodic `/api/version` refresh keeps long-lived tabs up to date.",
      },
    ],
    artifacts: {
      "aarch64-apple-darwin": { path: `v${controllerVersion}/pm-darwin`, sha256: "0".repeat(64) },
      "x86_64-unknown-linux-gnu": { path: `v${controllerVersion}/pm-linux-x86_64`, sha256: "0".repeat(64) },
      "aarch64-unknown-linux-gnu": { path: `v${controllerVersion}/pm-linux-aarch64`, sha256: "0".repeat(64) },
    },
  };

  const stableZip = loadZipPayload(clientVersion);
  const stableDmg = loadDmgPayload(clientVersion);
  const stableZipKey = `client/v${clientVersion}/Puppet-Master-${clientVersion}-aarch64-apple-darwin.zip`;
  const stableDmgKey = `client/v${clientVersion}/Puppet-Master-${clientVersion}.dmg`;

  const clientStableManifest = {
    version: clientVersion,
    publishedAt: nowIso,
    notes:
      "- **Click-to-update** downloads, verifies Ed25519 + SHA-256 + `codesign`, swaps `Puppet Master.app`, and relaunches.\n" +
      "- **Release channels** (`stable` / `dev`) selectable in Settings → About.\n" +
      "- Unified update modal handles desktop app and controller updates together.",
    recentNotes: [
      {
        version: clientVersion,
        publishedAt: nowIso,
        notes:
          "- **Click-to-update** downloads, verifies Ed25519 + SHA-256 + `codesign`, swaps `Puppet Master.app`, and relaunches.\n" +
          "- **Release channels** (`stable` / `dev`) selectable in Settings → About.\n" +
          "- Unified update modal handles desktop app and controller updates together.",
      },
      {
        version: "0.1.1",
        publishedAt: "2026-12-11T18:00:00Z",
        notes: "- Color emoji keep their native colors in the Metal terminal renderer.",
      },
    ],
    artifacts: {
      "aarch64-apple-darwin": {
        path: stableZipKey,
        sha256: sha256(stableZip.bytes),
        sizeBytes: stableZip.bytes.length,
        format: "macos-app-zip",
        dmgPath: stableDmgKey,
        dmgSha256: sha256(stableDmg),
      },
      "x86_64-unknown-linux-gnu": {
        path: stableZipKey,
        sha256: sha256(stableZip.bytes),
        sizeBytes: stableZip.bytes.length,
        format: "macos-app-zip",
        dmgPath: stableDmgKey,
        dmgSha256: sha256(stableDmg),
      },
      "aarch64-unknown-linux-gnu": {
        path: stableZipKey,
        sha256: sha256(stableZip.bytes),
        sizeBytes: stableZip.bytes.length,
        format: "macos-app-zip",
        dmgPath: stableDmgKey,
        dmgSha256: sha256(stableDmg),
      },
    },
  };

  const devZip = loadZipPayload(clientDevVersion);
  const devDmg = loadDmgPayload(clientDevVersion);
  const devZipKey = `client/v${clientDevVersion}/Puppet-Master-${clientDevVersion}-aarch64-apple-darwin.zip`;
  const devDmgKey = `client/v${clientDevVersion}/Puppet-Master-${clientDevVersion}.dmg`;
  const clientDevManifest = {
    version: clientDevVersion,
    channel: "dev",
    publishedAt: nowIso,
    notes:
      "- **Dev preview**: experimental `dev` channel build with live channel switching.\n" +
      "- Includes everything from `0.2.0` plus early updater telemetry.",
    recentNotes: [
      {
        version: clientDevVersion,
        publishedAt: nowIso,
        notes:
          "- **Dev preview**: experimental `dev` channel build with live channel switching.\n" +
          "- Includes everything from `0.2.0` plus early updater telemetry.",
      },
      ...clientStableManifest.recentNotes,
    ],
    artifacts: {
      "aarch64-apple-darwin": {
        path: devZipKey,
        sha256: sha256(devZip.bytes),
        sizeBytes: devZip.bytes.length,
        format: "macos-app-zip",
        dmgPath: devDmgKey,
        dmgSha256: sha256(devDmg),
      },
      "x86_64-unknown-linux-gnu": {
        path: devZipKey,
        sha256: sha256(devZip.bytes),
        sizeBytes: devZip.bytes.length,
        format: "macos-app-zip",
        dmgPath: devDmgKey,
        dmgSha256: sha256(devDmg),
      },
      "aarch64-unknown-linux-gnu": {
        path: devZipKey,
        sha256: sha256(devZip.bytes),
        sizeBytes: devZip.bytes.length,
        format: "macos-app-zip",
        dmgPath: devDmgKey,
        dmgSha256: sha256(devDmg),
      },
    },
  };

  const map = new Map();
  const addJson = (path, obj) => {
    const body = Buffer.from(`${JSON.stringify(obj, null, 2)}\n`, "utf8");
    map.set(path, { body, type: "application/json" });
    map.set(`${path}.sig`, { body: Buffer.from(signBytes(body), "utf8"), type: "text/plain" });
  };
  const addBin = (path, body) => {
    map.set(path, { body, type: "application/octet-stream" });
    map.set(`${path}.sig`, { body: Buffer.from(signBytes(body), "utf8"), type: "text/plain" });
  };

  const controllerDevManifest = {
    ...controllerManifest,
    version: controllerDevVersion,
    channel: "dev",
    notes:
      "- **Dev channel preview**: testing curated notification notes on the `dev` channel.\n" +
      "- **Multi-release history** shows every skipped version newer than what you run.",
    recentNotes: [
      {
        version: controllerDevVersion,
        publishedAt: nowIso,
        notes:
          "- **Dev channel preview**: testing curated notification notes on the `dev` channel.\n" +
          "- **Multi-release history** shows every skipped version newer than what you run.",
      },
      ...controllerManifest.recentNotes,
    ],
  };

  addJson("/latest.json", controllerManifest);
  addJson("/channels/dev.json", controllerDevManifest);
  addJson(`/v${controllerVersion}/release.json`, controllerManifest);
  addJson(`/v${controllerDevVersion}/release.json`, controllerDevManifest);
  addJson("/client/latest.json", clientStableManifest);
  addJson(`/client/v${clientVersion}/release.json`, clientStableManifest);
  addJson("/client/channels/dev.json", clientDevManifest);
  addJson(`/client/v${clientDevVersion}/release.json`, clientDevManifest);
  addBin(`/${stableZipKey}`, stableZip.bytes);
  addBin(`/${stableDmgKey}`, stableDmg);
  addBin(`/${devZipKey}`, devZip.bytes);
  addBin(`/${devDmgKey}`, devDmg);
  return { map, hasRealZip: stableZip.real };
}

const server = http.createServer(async (req, res) => {
  const urlPath = (req.url ?? "/").split("?")[0];
  const { map } = buildResponses();
  const entry = map.get(urlPath);
  if (!entry) {
    res.writeHead(404, { "Content-Type": "text/plain" });
    res.end(`not found: ${urlPath}\n`);
    return;
  }
  if (slowMs > 0 && urlPath.endsWith(".zip")) {
    res.writeHead(200, {
      "Content-Type": entry.type,
      "Content-Length": String(entry.body.length),
    });
    const chunkSize = Math.max(1, Math.ceil(entry.body.length / 20));
    for (let offset = 0; offset < entry.body.length; offset += chunkSize) {
      res.write(entry.body.subarray(offset, offset + chunkSize));
      await new Promise((r) => setTimeout(r, Math.ceil(slowMs / 20)));
    }
    res.end();
    return;
  }
  res.writeHead(200, {
    "Content-Type": entry.type,
    "Content-Length": String(entry.body.length),
  });
  res.end(entry.body);
});

server.listen(port, host, () => {
  process.stdout.write(
    `mock-update-server listening on http://${host}:${port}\n` +
      `PM_RELEASE_PUBKEY=${publicKeyBase64}\n` +
      `controller latest=${controllerVersion}, client stable=${clientVersion}, client dev=${clientDevVersion}\n` +
      (clientZipPath ? `serving real client zip: ${clientZipPath}\n` : "serving placeholder client zip (pass --client-zip <path> for real swap/relaunch)\n"),
  );
});
