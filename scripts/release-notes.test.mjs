import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

import {
  MAX_NOTES_BYTES,
  assembleReleaseNotes,
  formatNotesPreview,
  missingNotesWarning,
  noteBelongsToChannel,
  parseReleaseNoteFilename,
  releaseConfirmPrompt,
} from "./release-notes.mjs";

function withTempDir(fn) {
  const dir = mkdtempSync(join(tmpdir(), "pm-release-notes-test-"));
  try {
    fn(dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("parseReleaseNoteFilename accepts semver markdown filenames and ignores other files", () => {
  assert.equal(parseReleaseNoteFilename("v0.11.4.md"), "0.11.4");
  assert.equal(parseReleaseNoteFilename("v0.11.4-dev.2.md"), "0.11.4-dev.2");
  assert.equal(parseReleaseNoteFilename("README.md"), null);
  assert.equal(parseReleaseNoteFilename("0.11.4.md"), null);
  assert.equal(parseReleaseNoteFilename("v0.11.md"), null);
});

test("channel membership keeps stable notes out of pre-release noise and dev notes off beta", () => {
  assert.equal(noteBelongsToChannel("0.11.4", null), true);
  assert.equal(noteBelongsToChannel("0.11.4-dev.1", null), false);
  assert.equal(noteBelongsToChannel("0.11.4", "dev"), true);
  assert.equal(noteBelongsToChannel("0.11.4-dev.1", "dev"), true);
  assert.equal(noteBelongsToChannel("0.11.4-beta.1", "dev"), false);
});

test("assembleReleaseNotes builds a newest-first rolling window from version files", () => {
  withTempDir((dir) => {
    writeFileSync(join(dir, "README.md"), "ignored");
    writeFileSync(join(dir, "v0.11.0.md"), "- Zero");
    writeFileSync(join(dir, "v0.11.1.md"), "- One");
    writeFileSync(join(dir, "v0.11.2.md"), "- Two");
    writeFileSync(join(dir, "v0.11.3.md"), "- Three");
    writeFileSync(join(dir, "v0.11.4-dev.1.md"), "- Dev only");
    writeFileSync(join(dir, "v0.11.4.md"), "- Four");
    writeFileSync(join(dir, "v0.11.5.md"), "- Five");
    writeFileSync(join(dir, "v0.12.0.md"), "- Future on master");

    const stable = assembleReleaseNotes({
      notesDir: dir,
      version: "0.11.5",
      channelName: null,
      publishedAt: "2026-12-14T18:00:00Z",
      dateForVersion: (v) => (v === "0.11.4" ? "2026-12-10T00:00:00Z" : null),
    });
    assert.equal(stable.notes, "- Five");
    assert.deepEqual(
      stable.recentNotes.map((e) => e.version),
      ["0.11.5", "0.11.4", "0.11.3", "0.11.2", "0.11.1"],
    );
    assert.equal(stable.recentNotes[0].publishedAt, "2026-12-14T18:00:00Z");
    assert.equal(stable.recentNotes[1].publishedAt, "2026-12-10T00:00:00Z");
    assert.ok(!("publishedAt" in stable.recentNotes[2]));

    const dev = assembleReleaseNotes({
      notesDir: dir,
      version: "0.11.4-dev.1",
      channelName: "dev",
      publishedAt: "2026-12-09T18:00:00Z",
    });
    assert.equal(dev.notes, "- Dev only");
    assert.deepEqual(
      dev.recentNotes.map((e) => e.version),
      ["0.11.4-dev.1", "0.11.3", "0.11.2", "0.11.1", "0.11.0"],
    );
  });
});

test("assembleReleaseNotes never falls back when the target file is missing and respects --notes override", () => {
  withTempDir((dir) => {
    writeFileSync(join(dir, "v0.11.3.md"), "- Three");
    const missing = assembleReleaseNotes({
      notesDir: dir,
      version: "0.11.4",
      channelName: null,
    });
    assert.equal(missing.notes, null);
    assert.deepEqual(
      missing.recentNotes.map((e) => e.version),
      ["0.11.3"],
    );

    const overrideFile = join(dir, "custom.md");
    writeFileSync(overrideFile, "- Override bullets\n");
    const overridden = assembleReleaseNotes({
      notesDir: dir,
      version: "0.11.4",
      channelName: null,
      overridePath: overrideFile,
      publishedAt: "2026-12-14T18:00:00Z",
    });
    assert.equal(overridden.notes, "- Override bullets");
    assert.deepEqual(
      overridden.recentNotes.map((e) => e.version),
      ["0.11.4", "0.11.3"],
    );
  });
});

test("assembleReleaseNotes rejects oversized note files", () => {
  withTempDir((dir) => {
    writeFileSync(join(dir, "v0.11.4.md"), "x".repeat(MAX_NOTES_BYTES + 1));
    assert.throws(
      () => assembleReleaseNotes({ notesDir: dir, version: "0.11.4", channelName: null }),
      /exceeding/,
    );
  });
});

test("formatNotesPreview shows curated notes and rolling history summary", () => {
  const preview = formatNotesPreview(
    "0.11.4",
    {
      notes: "- Shipped notes",
      recentNotes: [
        { version: "0.11.4", notes: "- Shipped notes" },
        { version: "0.11.3", notes: "- Older" },
      ],
    },
    { notesDirLabel: "release-notes" },
  );
  assert.match(preview, /Notification notes for 0\.11\.4:/);
  assert.match(preview, /- Shipped notes/);
  assert.match(preview, /Rolling history also includes: 0\.11\.3/);
});

test("missing release notes produce a prominent warning and explicit confirmation prompt", () => {
  const warning = missingNotesWarning("0.11.4", { notesDirLabel: "release-notes" });
  assert.match(warning, /^WARNING: no release notes found for 0\.11\.4\./);
  assert.match(warning, /release-notes\/v0\.11\.4\.md/);

  const preview = formatNotesPreview(
    "0.11.4",
    { notes: null, recentNotes: [] },
    { notesDirLabel: "release-notes" },
  );
  assert.match(preview, /^WARNING: no release notes found for 0\.11\.4\./);

  assert.equal(
    releaseConfirmPrompt("0.11.4", { hasNotes: false }),
    "No release notes found for 0.11.4. Continue without release notes? [y/N] ",
  );
  assert.equal(
    releaseConfirmPrompt("client 0.2.0", { hasNotes: true }),
    "Release client 0.2.0? [y/N] ",
  );
});
