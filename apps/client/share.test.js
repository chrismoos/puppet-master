import assert from "node:assert/strict";
import test from "node:test";
import { openShare } from "./web/share.js";

test("opens a tab before minting and adds the scoped token without rewriting the query", async () => {
  let opened = false;
  const tab = { location: {} };
  const open = () => {
    opened = true;
    return tab;
  };
  const mint = async () => {
    assert.equal(opened, true);
    assert.equal(tab.opener, null);
    return { token: "a+b", expiresInMs: 1000 };
  };
  await openShare(open, mint, "https://share.test/path?view=a%20b#report");
  assert.equal(tab.location.href, "https://share.test/path?view=a%20b&fwd_token=a%2Bb#report");
});

test("closes the reserved tab when minting fails", async () => {
  let closed = false;
  const tab = { location: {}, close() { closed = true; } };
  await assert.rejects(
    openShare(() => tab, async () => { throw Error("Access refused"); }, "https://share.test/"),
    /Access refused/,
  );
  assert.equal(closed, true);
  assert.equal(tab.location.href, undefined);
});
