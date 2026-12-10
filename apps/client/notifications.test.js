import assert from "node:assert/strict";
import test from "node:test";
import { notifications } from "./web/notifications.js";

test("permission is requested explicitly, and notification clicks return the session", async () => {
  const sent = [];
  let requested = 0;
  let focused = false;
  class Notification {
    static permission = "default";
    static async requestPermission() {
      requested += 1;
      return this.permission = "granted";
    }
    constructor(title, options) {
      sent.push(this);
      this.title = title;
      this.body = options.body;
    }
    close() { this.closed = true; this.onclose?.(); }
  }
  const platform = { isSecureContext: true, Notification, focus() { focused = true; } };
  const alerts = notifications(platform);
  assert.equal(alerts.show("session-1", "Needs input", "Question", "1"), false);
  assert.equal(requested, 0);
  assert.equal(await alerts.request(), "granted");
  assert.equal(alerts.show("session-1", "Needs input", "Question", "1"), true);
  alerts.show("session-1", "Needs input", "Updated", "1");
  assert.equal(sent[0].closed, true);
  assert.equal(sent[1].body, "Updated");
  sent[1].onclick();
  assert.equal(focused, true);
  assert.equal(alerts.takeTarget(), "1");
  assert.equal(alerts.takeTarget(), "");
});

test("approval notifications return their decision target and can be revoked", () => {
  const sent = [];
  class Notification {
    static permission = "granted";
    constructor() { sent.push(this); }
    close() { this.closed = true; this.onclose?.(); }
  }
  const alerts = notifications({ isSecureContext: true, Notification, focus() {} });
  alerts.show("approval:abc", "Approval requested", "Read", "approval:abc");
  sent[0].onclick();
  assert.equal(alerts.takeTarget(), "approval:abc");
  alerts.show("approval:abc", "Approval requested", "Read", "approval:abc");
  alerts.close("approval:abc");
  assert.equal(sent[1].closed, true);
  assert.equal(sent[1].onclick, null);
  assert.equal(alerts.takeTarget(), "");
});

test("alert sound is off by default and uses the stored preference after reloading", () => {
  const storage = new Map();
  let tones = 0;
  const browser = {
    localStorage: {
      getItem: (key) => storage.get(key),
      setItem: (key, value) => storage.set(key, value),
    },
    AudioContext: class {
      state = "running";
      currentTime = 1;
      createOscillator() {
        return {
          frequency: {},
          connect() {},
          start() { tones += 1; },
          stop(at) { assert.equal(at, 1.13); },
        };
      }
      createGain() { return { gain: {}, connect() {} }; }
    },
  };
  const first = notifications(browser);
  first.chime();
  assert.equal(tones, 0);
  first.setSound(true);
  first.chime();
  assert.equal(tones, 1);
  const next = notifications(browser);
  assert.equal(next.soundEnabled(), true);
  next.chime();
  assert.equal(tones, 1);
  next.unlockSound();
  next.chime();
  assert.equal(tones, 2);
  next.setSound(false);
  next.chime();
  assert.equal(tones, 2);
});
