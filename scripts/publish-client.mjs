#!/usr/bin/env node
// Cuts a native desktop client release (apps/client): unlock the signing key,
// gates, notarized macOS bundle + zip + dmg, Ed25519 sign, upload to
// dl.puppet-master.xyz/client/, tag client-v<version>.
//
//   ./scripts/publish-client.mjs [patch|minor|major] [--channel NAME]
//                                [--notes PATH] [--dry-run] [--skip-tests] [--yes]
//   ./scripts/publish-client.mjs promote <pre-release> [--notes PATH] [--dry-run]
//                                [--skip-tests] [--yes]

import { spawnSync } from "node:child_process";
import { createHash, createPrivateKey, sign as signEd25519 } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { isatty } from "node:tty";
import { fileURLToPath } from "node:url";

import {
  assembleReleaseNotes,
  compareVersions,
  formatNotesPreview,
  parseVersion,
  releaseConfirmPrompt,
} from "./release-notes.mjs";
import { findLeakedLocalPaths } from "./publish.mjs";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const CLIENT_DIR = join(ROOT, "apps", "client");
const CLIENT_MANIFEST = join(CLIENT_DIR, "Cargo.toml");
const CLIENT_LOCK = join(CLIENT_DIR, "Cargo.lock");
const CLIENT_NOTES_DIR = join(CLIENT_DIR, "release-notes");
const STAGE = join(ROOT, "dist", "client-release");

const BUCKET_URL = process.env.PM_BASE_URL ?? "https://dl.puppet-master.xyz";
const RCLONE_BUCKET = process.env.PM_R2_BUCKET ?? "puppet-master-dl";
const RCLONE_REMOTE = process.env.PM_R2_REMOTE ?? "r2";
const SIGNING_KEY =
  process.env.PM_RELEASE_KEY ?? join(process.env.HOME ?? "", ".config/puppet-master/release-key.pem");

const CLIENT_PREFIX = "client";
const CLIENT_TAG_PREFIX = "client-v";
const IMMUTABLE = "public, max-age=31536000, immutable";
const ALWAYS_FRESH = "public, max-age=60, must-revalidate";
export const RESERVED_CHANNELS = ["stable", "latest", "channels"];

export function isChannelName(name) {
  return /^[a-z][a-z0-9]*$/.test(name) && !RESERVED_CHANNELS.includes(name);
}

export function parseClientArgs(args) {
  const channelIndex = args.indexOf("--channel");
  const channel = channelIndex === -1 ? null : (args[channelIndex + 1] ?? "");
  const notesIndex = args.indexOf("--notes");
  const notesPath = notesIndex === -1 ? null : (args[notesIndex + 1] ?? "");
  const positional = args.filter(
    (a, index) =>
      !a.startsWith("--") &&
      (channelIndex === -1 || index !== channelIndex + 1) &&
      (notesIndex === -1 || index !== notesIndex + 1),
  );
  const [command = null, commandArg = null] = positional;
  const bump = command === "promote" ? null : command;
  return {
    command,
    commandArg,
    channel,
    notesPath,
    bump,
    dryRun: args.includes("--dry-run"),
    skipTests: args.includes("--skip-tests"),
    yes: args.includes("--yes"),
  };
}

class PublishError extends Error {}
function die(message) {
  throw new PublishError(message);
}

function core({ major, minor, patch }) {
  return `${major}.${minor}.${patch}`;
}

function bumpCore(parsed, how) {
  if (how === "major") return `${parsed.major + 1}.0.0`;
  if (how === "minor") return `${parsed.major}.${parsed.minor + 1}.0`;
  if (how === "patch") return `${parsed.major}.${parsed.minor}.${parsed.patch + 1}`;
  die("say patch, minor, or major");
}

export function nextClientVersion(version, how) {
  const parsed = parseVersion(version);
  if (!parsed) die(`cannot bump ${version}`);
  if (parsed.pre !== null) {
    die(
      `${version} is a pre-release. Promote it with \`make client-promote FROM=${version}\`, or ` +
        "publish another channel build with CHANNEL=<name>",
    );
  }
  return bumpCore(parsed, how ?? "patch");
}

export function nextClientChannelVersion(version, how, channelName, tags) {
  const parsed = parseVersion(version);
  if (!parsed) die(`cannot bump ${version}`);
  if (!isChannelName(channelName)) {
    die(
      `${JSON.stringify(channelName)} is not a channel name: lowercase letters and digits, ` +
        `starting with a letter, and not ${RESERVED_CHANNELS.join(", ")}`,
    );
  }
  let target = how === null && parsed.pre !== null ? core(parsed) : bumpCore(parsed, how ?? "patch");
  while (tags.includes(`${CLIENT_TAG_PREFIX}${target}`)) target = bumpCore(parseVersion(target), "patch");
  const pattern = new RegExp(`^${CLIENT_TAG_PREFIX}${target.replace(/\./g, "\\.")}-${channelName}\\.(\\d+)$`);
  const highest = tags
    .map((tag) => pattern.exec(tag)?.[1])
    .filter((n) => n !== undefined)
    .reduce((max, n) => Math.max(max, Number(n)), 0);
  return `${target}-${channelName}.${highest + 1}`;
}

export function stableClientFromPreRelease(version) {
  const parsed = parseVersion(version);
  if (!parsed || parsed.pre === null) die(`${version} is not a pre-release`);
  return core(parsed);
}

export function clientPointerKey(channelName) {
  return channelName === null
    ? `${CLIENT_PREFIX}/latest.json`
    : `${CLIENT_PREFIX}/channels/${channelName}.json`;
}

export function clientReleaseManifest(
  version,
  artifacts,
  { channel = null, promotedFrom = null, publishedAt = null, notes = null, recentNotes = [] } = {},
) {
  const manifest = { version, artifacts };
  if (channel !== null) manifest.channel = channel;
  if (promotedFrom !== null) manifest.promotedFrom = promotedFrom;
  if (publishedAt !== null) manifest.publishedAt = publishedAt;
  if (notes !== null) manifest.notes = notes;
  if (recentNotes.length > 0) manifest.recentNotes = recentNotes;
  return manifest;
}

function run(command, commandArgs, options = {}) {
  const result = spawnSync(command, commandArgs, {
    cwd: ROOT,
    stdio: options.capture ? ["ignore", "pipe", "pipe"] : "inherit",
    encoding: "utf8",
    ...options,
  });
  if (result.error || result.status !== 0) {
    const reason = result.error ? `\n${result.error.message}` : "";
    const detail = options.capture && result.stderr ? `\n${result.stderr}` : "";
    die(`${command} ${commandArgs.join(" ")} failed${reason}${detail}`);
  }
  return (result.stdout ?? "").trim();
}

function capture(command, commandArgs) {
  return run(command, commandArgs, { capture: true });
}

function tryCapture(command, commandArgs) {
  const result = spawnSync(command, commandArgs, { cwd: ROOT, encoding: "utf8" });
  return result.status === 0 ? result.stdout.trim() : null;
}

const STDIN_RETRY_MS = 20;
function readLine(prompt, { echo }) {
  process.stderr.write(prompt);
  const hadEcho = !echo && spawnSync("stty", ["-echo"], { stdio: ["inherit", "ignore", "ignore"] }).status === 0;
  try {
    const buffer = Buffer.alloc(4096);
    let length = 0;
    while (length < buffer.length) {
      let read;
      try {
        read = readSync(0, buffer, length, 1, null);
      } catch (error) {
        if (error.code === "EAGAIN") {
          Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, STDIN_RETRY_MS);
          continue;
        }
        break;
      }
      if (read === 0 || buffer[length] === 0x0a) break;
      length += read;
    }
    return buffer.subarray(0, length).toString("utf8").replace(/\r$/, "");
  } finally {
    if (hadEcho) spawnSync("stty", ["echo"], { stdio: ["inherit", "ignore", "ignore"] });
    if (!echo) process.stderr.write("\n");
  }
}

let cachedKey = null;
function releaseKey() {
  if (cachedKey) return cachedKey;
  let pem;
  try {
    pem = readFileSync(SIGNING_KEY, "utf8");
  } catch {
    die(`no release key at ${SIGNING_KEY}; create one with ./scripts/publish.mjs keygen`);
  }
  const passphrase = process.env.PM_RELEASE_KEY_PASSPHRASE ?? readLine("release key passphrase: ", { echo: false });
  try {
    cachedKey = createPrivateKey({ key: pem, passphrase });
  } catch {
    die("the release key could not be unlocked; wrong passphrase?");
  }
  return cachedKey;
}

function sign(path) {
  const signature = signEd25519(null, readFileSync(path), releaseKey());
  writeFileSync(`${path}.sig`, `${signature.toString("base64")}\n`);
  return `${path}.sig`;
}

function digest(path) {
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}

function currentClientVersion() {
  const manifest = readFileSync(CLIENT_MANIFEST, "utf8");
  const version = manifest.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
  if (!version) die("apps/client/Cargo.toml has no package version");
  return version;
}

export function clientLockRefreshArgs(manifestPath = CLIENT_MANIFEST) {
  return ["update", "--workspace", "--offline", "--manifest-path", manifestPath];
}

function writeClientVersion(version) {
  const manifest = readFileSync(CLIENT_MANIFEST, "utf8");
  const updated = manifest.replace(/^version\s*=\s*"[^"]+"/m, `version = "${version}"`);
  if (updated === manifest) die("could not update version in apps/client/Cargo.toml");
  writeFileSync(CLIENT_MANIFEST, updated);
  run("cargo", clientLockRefreshArgs(CLIENT_MANIFEST), { capture: true });
}

function allClientTags() {
  return capture("git", ["tag", "-l", `${CLIENT_TAG_PREFIX}*`]).split("\n").filter(Boolean);
}

function clientTagPublishedAt(version) {
  return tryCapture("git", ["log", "-1", "--format=%cI", `${CLIENT_TAG_PREFIX}${version}`]);
}

function upload(localPath, key, cacheControl, dryRun) {
  if (dryRun) {
    process.stderr.write(`publish-client: would upload ${key}\n`);
    return;
  }
  run("rclone", [
    "copyto",
    localPath,
    `${RCLONE_REMOTE}:${RCLONE_BUCKET}/${key}`,
    "--header-upload",
    `Cache-Control: ${cacheControl}`,
  ]);
}

function requireReachable(key, expected, dryRun) {
  if (dryRun) return;
  const url = `${BUCKET_URL}/${key}`;
  const body = tryCapture("curl", ["-fsSL", url]);
  if (body === null) die(`uploaded ${key} but ${url} does not serve it`);
  if (expected !== undefined && body.trimEnd() !== expected.trimEnd()) {
    die(`${url} serves different bytes than were uploaded`);
  }
}

function requireCleanTree() {
  if (capture("git", ["status", "--porcelain"]) !== "") {
    die("the working tree has changes; commit or stash them first");
  }
}

function requireBucket(dryRun) {
  if (dryRun) return;
  if (tryCapture("rclone", ["lsf", "--max-depth", "1", `${RCLONE_REMOTE}:${RCLONE_BUCKET}`]) === null) {
    die(`${RCLONE_REMOTE}:${RCLONE_BUCKET} is not reachable`);
  }
}

function requireVersionUnpublished(version) {
  const url = `${BUCKET_URL}/${CLIENT_PREFIX}/v${version}/release.json`;
  const status = tryCapture("curl", ["-fsS", "-o", "/dev/null", "-w", "%{http_code}", url]);
  if (status && status !== "404") {
    die(`${url} already returns ${status}; releases are never overwritten`);
  }
}

function buildAndUploadClient({ version, channelName, promotedFrom, publishedAt, assembledNotes, dryRun }) {
  if (process.platform !== "darwin" || process.arch !== "arm64") {
    die("macOS client releases must be built on an Apple Silicon Mac");
  }
  const gitRev = capture("git", ["rev-parse", "--short", "HEAD"]);
  rmSync(STAGE, { recursive: true, force: true });
  mkdirSync(STAGE, { recursive: true });

  run(join(CLIENT_DIR, "release-macos.sh"), [], {
    env: {
      ...process.env,
      PM_CLIENT_DIST: STAGE,
      PM_CLIENT_VERSION: version,
      PM_GIT_REV: gitRev,
    },
  });

  const zipName = `Puppet-Master-${version}-aarch64-apple-darwin.zip`;
  const dmgName = `Puppet-Master-${version}.dmg`;
  const zipPath = join(STAGE, zipName);
  const dmgPath = join(STAGE, dmgName);
  if (!existsSync(zipPath) || !existsSync(dmgPath)) {
    die(`expected ${zipName} and ${dmgName} in ${STAGE}`);
  }
  const appBinary = join(
    resolve(ROOT, process.env.CARGO_TARGET_DIR || join(process.env.HOME ?? "", ".cache", "pm-client")),
    "Puppet Master.app",
    "Contents",
    "MacOS",
    "pm-client",
  );
  if (existsSync(appBinary)) {
    const leaked = findLeakedLocalPaths(readFileSync(appBinary));
    if (leaked.length > 0) {
      die(`${appBinary} contains local host path(s): ${leaked.join(", ")}`);
    }
  }

  const zipKey = `${CLIENT_PREFIX}/v${version}/${zipName}`;
  const dmgKey = `${CLIENT_PREFIX}/v${version}/${dmgName}`;
  const zipSig = sign(zipPath);
  const dmgSig = sign(dmgPath);

  upload(zipPath, zipKey, IMMUTABLE, dryRun);
  upload(zipSig, `${zipKey}.sig`, IMMUTABLE, dryRun);
  upload(dmgPath, dmgKey, IMMUTABLE, dryRun);
  upload(dmgSig, `${dmgKey}.sig`, IMMUTABLE, dryRun);

  const artifacts = {
    "aarch64-apple-darwin": {
      path: zipKey,
      sha256: digest(zipPath),
      sizeBytes: statSync(zipPath).size,
      format: "macos-app-zip",
      dmgPath: dmgKey,
      dmgSha256: digest(dmgPath),
    },
  };

  const manifestObj = clientReleaseManifest(version, artifacts, {
    channel: channelName,
    promotedFrom,
    publishedAt,
    notes: assembledNotes.notes,
    recentNotes: assembledNotes.recentNotes,
  });
  const manifestPath = join(STAGE, "release.json");
  const manifestBody = `${JSON.stringify(manifestObj, null, 2)}\n`;
  writeFileSync(manifestPath, manifestBody);
  const manifestSig = sign(manifestPath);

  const versionManifestKey = `${CLIENT_PREFIX}/v${version}/release.json`;
  upload(manifestPath, versionManifestKey, IMMUTABLE, dryRun);
  upload(manifestSig, `${versionManifestKey}.sig`, IMMUTABLE, dryRun);
  requireReachable(versionManifestKey, manifestBody, dryRun);
  requireReachable(`${zipKey}.sig`, undefined, dryRun);
  requireReachable(`${dmgKey}.sig`, undefined, dryRun);

  const pointer = clientPointerKey(channelName);
  upload(manifestPath, pointer, ALWAYS_FRESH, dryRun);
  upload(manifestSig, `${pointer}.sig`, ALWAYS_FRESH, dryRun);
  requireReachable(pointer, manifestBody, dryRun);
}

async function main() {
  if (process.env.PM_RELEASE_PUBKEY) {
    die("unset PM_RELEASE_PUBKEY before cutting a release");
  }
  const { command, commandArg, channel, notesPath, bump, dryRun, skipTests, yes } = parseClientArgs(
    process.argv.slice(2),
  );
  if (command !== "promote" && bump !== null && !["patch", "minor", "major"].includes(bump)) {
    die("say patch, minor, or major");
  }
  if (channel !== null && !isChannelName(channel)) {
    die(`${JSON.stringify(channel)} is not a channel name`);
  }
  if (notesPath === "") die("--notes requires a file path");

  releaseKey();
  requireCleanTree();
  requireBucket(dryRun);

  let version;
  let promotedFrom = null;
  let channelName = channel;
  if (command === "promote") {
    if (!commandArg) die("say which pre-release to promote, e.g. promote 0.2.0-dev.1");
    promotedFrom = commandArg;
    version = stableClientFromPreRelease(commandArg);
    channelName = null;
    if (tryCapture("git", ["rev-parse", "--verify", `${CLIENT_TAG_PREFIX}${commandArg}^{commit}`]) === null) {
      die(`no tag ${CLIENT_TAG_PREFIX}${commandArg} here`);
    }
  } else {
    version =
      channel === null
        ? nextClientVersion(currentClientVersion(), bump)
        : nextClientChannelVersion(currentClientVersion(), bump, channel, allClientTags());
  }

  requireVersionUnpublished(version);
  const publishedAt = new Date().toISOString();
  const assembledNotes = assembleReleaseNotes({
    notesDir: CLIENT_NOTES_DIR,
    version,
    channelName,
    publishedAt,
    overridePath: notesPath ? resolve(ROOT, notesPath) : null,
    dateForVersion: clientTagPublishedAt,
  });

  const preview = formatNotesPreview(version, assembledNotes, {
    notesDirLabel: "apps/client/release-notes",
  });
  process.stderr.write(`\npublish-client: about to release ${version}\n\n${preview}\n\n`);
  if (!yes) {
    const hasNotes = assembledNotes.notes !== null;
    if (!isatty(0)) {
      die(
        hasNotes
          ? "no terminal to confirm; review notes above and pass --yes"
          : `no release notes found for client ${version} and no terminal to confirm; add apps/client/release-notes/v${version}.md or pass --yes`,
      );
    }
    const prompt = releaseConfirmPrompt(`client ${version}`, { hasNotes });
    const answer = readLine(prompt, { echo: true }).trim().toLowerCase();
    if (answer !== "y" && answer !== "yes") die(`stopped before releasing client ${version}`);
  }

  if (!skipTests) {
    run("make", ["client-test"]);
  }

  let bumped = false;
  let committed = false;
  try {
    bumped = true;
    writeClientVersion(version);
    if (!dryRun) {
      run("git", ["commit", "-am", `Release desktop client ${version}.`]);
      committed = true;
    }
    buildAndUploadClient({ version, channelName, promotedFrom, publishedAt, assembledNotes, dryRun });
    if (dryRun) {
      run("git", ["checkout", "--", CLIENT_MANIFEST, CLIENT_LOCK], { capture: true });
      process.stderr.write(`publish-client: dry run complete for ${version}\n`);
      return;
    }
    run("git", ["tag", "-a", `${CLIENT_TAG_PREFIX}${version}`, "-m", `Release desktop client ${version}.`]);
    process.stderr.write(
      `publish-client: ${version} is live. Push with: git push origin HEAD ${CLIENT_TAG_PREFIX}${version}\n`,
    );
  } catch (error) {
    if (bumped) {
      if (committed) {
        run("git", ["reset", "--hard", "HEAD~1"], { capture: true });
      } else {
        run("git", ["checkout", "--", CLIENT_MANIFEST, CLIENT_LOCK], { capture: true });
      }
    }
    throw error;
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    await main();
  } catch (error) {
    if (!(error instanceof PublishError)) throw error;
    process.stderr.write(`publish-client: ${error.message}\n`);
    process.exit(1);
  }
}
