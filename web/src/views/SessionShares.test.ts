import { create } from "@bufbuild/protobuf";
import { describe, expect, it } from "vitest";
import { SessionForwardSchema } from "@puppet-master/client-core/gen/pm/v1/pm_pb";
import { moreSharesLabel, shareDetail, shareName } from "./SessionShares";

const NOW = 1_700_000_000_000;
const MINUTE_MS = 60_000;

describe("share name", () => {
  it("prefers the label, then the shared path, then the port", () => {
    expect(shareName(create(SessionForwardSchema, { label: "vite-dev", sourcePath: "dist", workerPort: 5173 }))).toBe("vite-dev");
    expect(shareName(create(SessionForwardSchema, { sourcePath: "docs-preview", workerPort: 5173 }))).toBe("docs-preview");
    expect(shareName(create(SessionForwardSchema, { workerPort: 5173 }))).toBe("port 5173");
  });
});

describe("share detail", () => {
  it("names a port share by its port and age", () => {
    const forward = create(SessionForwardSchema, { workerPort: 5173, createdAtUnixMs: BigInt(NOW - 12 * MINUTE_MS) });
    expect(shareDetail(forward, NOW)).toBe("port 5173 · 12m");
  });

  it("names a shared directory as a folder", () => {
    const forward = create(SessionForwardSchema, { sourcePath: "docs-preview", createdAtUnixMs: BigInt(NOW - 30_000) });
    expect(shareDetail(forward, NOW)).toBe("folder · 30s");
  });

  it("says why a share is down instead of its age", () => {
    expect(shareDetail(create(SessionForwardSchema, { workerPort: 8080, targetReachable: false }), NOW)).toBe("not running");
    expect(shareDetail(create(SessionForwardSchema, { sourcePath: "docs", targetReachable: false }), NOW)).toBe("not being served");
  });

  it("treats an unprobed share as up", () => {
    const forward = create(SessionForwardSchema, { workerPort: 3000, createdAtUnixMs: BigInt(NOW) });
    expect(shareDetail(forward, NOW)).toBe("port 3000 · 0s");
  });
});

describe("more shares label", () => {
  it("counts the shares behind the newest one", () => {
    expect(moreSharesLabel(4)).toBe("3 more");
    expect(moreSharesLabel(2)).toBe("1 more");
  });

  it("is empty when the newest share is the only one", () => {
    expect(moreSharesLabel(1)).toBe("");
    expect(moreSharesLabel(0)).toBe("");
  });
});
