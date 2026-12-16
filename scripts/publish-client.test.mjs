import assert from "node:assert/strict";
import test from "node:test";

import {
  clientLockRefreshArgs,
  clientPointerKey,
  clientReleaseManifest,
  nextClientChannelVersion,
  nextClientVersion,
  parseClientArgs,
  stableClientFromPreRelease,
} from "./publish-client.mjs";

test("client publish args parse bump, channel, promote, and notes flag", () => {
  assert.deepEqual(parseClientArgs(["minor", "--channel", "dev", "--notes", "n.md", "--dry-run"]), {
    command: "minor",
    commandArg: null,
    channel: "dev",
    notesPath: "n.md",
    bump: "minor",
    dryRun: true,
    skipTests: false,
    yes: false,
  });
  assert.deepEqual(parseClientArgs(["promote", "0.2.0-dev.1", "--yes"]), {
    command: "promote",
    commandArg: "0.2.0-dev.1",
    channel: null,
    notesPath: null,
    bump: null,
    dryRun: false,
    skipTests: false,
    yes: true,
  });
});

test("client versioning counts against client-v tags independently of daemon tags", () => {
  assert.equal(nextClientVersion("0.1.0", null), "0.1.1");
  assert.equal(nextClientVersion("0.1.0", "minor"), "0.2.0");
  assert.throws(() => nextClientVersion("0.2.0-dev.1", "patch"), /promote/);

  const tags = ["client-v0.1.0", "client-v0.2.0-dev.1", "client-v0.2.0-dev.2"];
  assert.equal(nextClientChannelVersion("0.1.0", "minor", "dev", tags), "0.2.0-dev.3");
  assert.equal(nextClientChannelVersion("0.2.0-dev.2", null, "dev", tags), "0.2.0-dev.3");
  assert.equal(stableClientFromPreRelease("0.2.0-dev.2"), "0.2.0");
});

test("client pointer keys live under client/ without colliding with daemon pointers", () => {
  assert.equal(clientPointerKey(null), "client/latest.json");
  assert.equal(clientPointerKey("dev"), "client/channels/dev.json");
});

test("client manifest includes optional channel, publishedAt, notes, and recentNotes only when present", () => {
  const minimal = clientReleaseManifest("0.2.0", {
    "aarch64-apple-darwin": {
      path: "client/v0.2.0/Puppet-Master-0.2.0-aarch64-apple-darwin.zip",
      sha256: "abc",
      sizeBytes: 1234,
      format: "macos-app-zip",
      dmgPath: "client/v0.2.0/Puppet-Master-0.2.0.dmg",
      dmgSha256: "def",
    },
  });
  assert.deepEqual(Object.keys(minimal), ["version", "artifacts"]);

  const full = clientReleaseManifest("0.2.0-dev.1", {}, {
    channel: "dev",
    publishedAt: "2026-12-14T18:00:00Z",
    notes: "- Native updater",
    recentNotes: [{ version: "0.2.0-dev.1", publishedAt: "2026-12-14T18:00:00Z", notes: "- Native updater" }],
  });
  assert.equal(full.channel, "dev");
  assert.equal(full.publishedAt, "2026-12-14T18:00:00Z");
  assert.equal(full.notes, "- Native updater");
  assert.equal(full.recentNotes.length, 1);
});

test("client lock refresh updates the workspace offline without dumping cargo metadata", () => {
  assert.deepEqual(clientLockRefreshArgs("/repo/apps/client/Cargo.toml"), [
    "update",
    "--workspace",
    "--offline",
    "--manifest-path",
    "/repo/apps/client/Cargo.toml",
  ]);
});
