import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

export const MAX_NOTES_BYTES = 8 * 1024;
export const RECENT_NOTES_LIMIT = 5;

export function parseVersion(text) {
  const match = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$/.exec(text);
  if (!match) return null;
  const [, major, minor, patch, pre] = match;
  return { major: Number(major), minor: Number(minor), patch: Number(patch), pre: pre ?? null };
}

export function compareVersions(a, b) {
  const left = parseVersion(a);
  const right = parseVersion(b);
  if (!left || !right) throw new Error(`cannot compare ${a} and ${b}`);
  for (const part of ["major", "minor", "patch"]) {
    if (left[part] !== right[part]) return left[part] < right[part] ? -1 : 1;
  }
  if (left.pre === null || right.pre === null) {
    if (left.pre === right.pre) return 0;
    return left.pre === null ? 1 : -1;
  }
  const lefts = left.pre.split(".");
  const rights = right.pre.split(".");
  for (let i = 0; i < Math.max(lefts.length, rights.length); i += 1) {
    if (lefts[i] === undefined) return -1;
    if (rights[i] === undefined) return 1;
    const numeric = /^\d+$/.test(lefts[i]) && /^\d+$/.test(rights[i]);
    if (numeric) {
      const diff = Number(lefts[i]) - Number(rights[i]);
      if (diff !== 0) return diff < 0 ? -1 : 1;
    } else if (lefts[i] !== rights[i]) {
      return lefts[i] < rights[i] ? -1 : 1;
    }
  }
  return 0;
}

export function preReleaseChannel(version) {
  const parsed = parseVersion(version);
  if (!parsed || parsed.pre === null) return null;
  return parsed.pre.split(".").find((part) => !/^\d+$/.test(part)) ?? null;
}

export function parseReleaseNoteFilename(filename) {
  const match = /^v(.+)\.md$/.exec(filename);
  if (!match) return null;
  return parseVersion(match[1]) ? match[1] : null;
}

export function noteBelongsToChannel(version, channelName) {
  const parsed = parseVersion(version);
  if (!parsed) return false;
  if (parsed.pre === null) return true;
  if (channelName === null) return false;
  return preReleaseChannel(version) === channelName;
}

function readNotesFile(filePath, maxBytes = MAX_NOTES_BYTES) {
  const raw = readFileSync(filePath, "utf8").replace(/\r\n/g, "\n").trim();
  if (!raw) return null;
  const size = Buffer.byteLength(raw, "utf8");
  if (size > maxBytes) {
    throw new Error(`${filePath} is ${size} bytes, exceeding the ${maxBytes}-byte notification notes limit`);
  }
  return raw;
}

/**
 * Assembles explicit notification notes for `version` and a rolling window of
 * recent releases from version-named files (`v<version>.md`) under `notesDir`.
 * Never falls back to CHANGELOG.md.
 */
export function assembleReleaseNotes({
  notesDir,
  version,
  channelName = null,
  publishedAt = null,
  overridePath = null,
  limit = RECENT_NOTES_LIMIT,
  dateForVersion = () => null,
}) {
  let currentNotes = null;
  if (overridePath !== null) {
    if (!existsSync(overridePath)) {
      throw new Error(`release notes file not found: ${overridePath}`);
    }
    currentNotes = readNotesFile(overridePath);
    if (currentNotes === null) {
      throw new Error(`release notes file is empty: ${overridePath}`);
    }
  } else if (notesDir && existsSync(join(notesDir, `v${version}.md`))) {
    currentNotes = readNotesFile(join(notesDir, `v${version}.md`));
  }

  const byVersion = new Map();
  if (notesDir && existsSync(notesDir)) {
    for (const filename of readdirSync(notesDir)) {
      const entryVersion = parseReleaseNoteFilename(filename);
      if (!entryVersion) continue;
      if (compareVersions(entryVersion, version) > 0) continue;
      if (!noteBelongsToChannel(entryVersion, channelName)) continue;
      const notes = readNotesFile(join(notesDir, filename));
      if (!notes) continue;
      const entryDate = entryVersion === version ? publishedAt : dateForVersion(entryVersion);
      const entry = { version: entryVersion, notes };
      if (entryDate) entry.publishedAt = entryDate;
      byVersion.set(entryVersion, entry);
    }
  }

  if (currentNotes !== null) {
    const entry = { version, notes: currentNotes };
    if (publishedAt) entry.publishedAt = publishedAt;
    byVersion.set(version, entry);
  }

  const recentNotes = [...byVersion.values()]
    .sort((a, b) => compareVersions(b.version, a.version))
    .slice(0, limit);

  return { notes: currentNotes, recentNotes };
}

export function missingNotesWarning(version, { notesDirLabel }) {
  return (
    `WARNING: no release notes found for ${version}.\n` +
    `Add ${notesDirLabel}/v${version}.md or pass --notes <file> to show changes in update notifications.`
  );
}

export function releaseConfirmPrompt(target, { hasNotes }) {
  if (!hasNotes) {
    return `No release notes found for ${target}. Continue without release notes? [y/N] `;
  }
  return `Release ${target}? [y/N] `;
}

export function formatNotesPreview(version, { notes, recentNotes }, { notesDirLabel }) {
  const lines = [];
  if (notes !== null) {
    lines.push(`Notification notes for ${version}:`);
    lines.push("");
    lines.push(notes);
  } else {
    lines.push(missingNotesWarning(version, { notesDirLabel }));
  }
  const older = recentNotes.filter((entry) => entry.version !== version).map((entry) => entry.version);
  if (older.length > 0) {
    lines.push("");
    lines.push(`Rolling history also includes: ${older.join(", ")}`);
  }
  return lines.join("\n");
}
