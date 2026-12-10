import assert from "node:assert/strict";
import test from "node:test";
import { terminalIme } from "./web/terminal-ime.js";

test("composition commits once and is canceled if its terminal changes", () => {
  const listeners = new Map();
  const committed = [];
  let document;
  const input = {
    style: {},
    setAttribute() {},
    addEventListener(type, listener) { listeners.set(type, listener); },
    focus() { document.activeElement = this; },
  };
  const canvas = {
    getBoundingClientRect() { return { left: 0, top: 0, width: 500 }; },
    focus() { document.activeElement = this; },
  };
  document = {
    activeElement: canvas,
    querySelector() { return canvas; },
    createElement() { return input; },
    body: { append() {} },
  };

  const ime = terminalIme(document, (owner, text) => committed.push([owner, text]));
  ime.setTarget("1:2:3");
  ime.position("1:2:3", 10, 20, 18, 13);
  assert.equal(document.activeElement, input);
  listeners.get("compositionstart")();
  listeners.get("compositionend")({ data: "漢字" });
  listeners.get("input")({ inputType: "insertText", data: "漢字" });
  assert.deepEqual(committed, [["1:2:3", "漢字"]]);

  listeners.get("compositionstart")();
  ime.setTarget("1:4:5");
  listeners.get("compositionend")({ data: "旧" });
  listeners.get("input")({ inputType: "insertText", data: "旧" });
  assert.deepEqual(committed, [["1:2:3", "漢字"]]);
  assert.equal(document.activeElement, canvas);
});

test("the input's focus counts as the canvas's focus", () => {
  globalThis.FocusEvent ??= class extends Event {};
  const listeners = new Map();
  const dispatched = [];
  let document;
  const input = {
    style: {},
    setAttribute() {},
    addEventListener(type, listener) { listeners.set(type, listener); },
    focus() { document.activeElement = this; listeners.get("focus")(); },
  };
  const canvas = {
    getBoundingClientRect() { return { left: 0, top: 0, width: 500 }; },
    focus() { document.activeElement = this; },
    dispatchEvent(event) { dispatched.push(event.type); },
  };
  document = {
    activeElement: canvas,
    querySelector() { return canvas; },
    createElement() { return input; },
    body: { append() {} },
  };

  const ime = terminalIme(document, () => {});
  ime.setTarget("1:2:3");
  ime.position("1:2:3", 10, 20, 18, 13);
  assert.deepEqual(dispatched, ["focus"]);
  listeners.get("blur")({ relatedTarget: canvas });
  assert.deepEqual(dispatched, ["focus"], "focus moving back to the canvas is not a blur");
  listeners.get("blur")({ relatedTarget: null });
  assert.deepEqual(dispatched, ["focus", "blur"]);
});

test("the input waits for a held pointer before taking focus", () => {
  globalThis.FocusEvent ??= class extends Event {};
  const documentListeners = new Map();
  let document;
  const input = {
    style: {},
    setAttribute() {},
    addEventListener() {},
    focus() { document.activeElement = this; },
  };
  const canvas = {
    getBoundingClientRect() { return { left: 0, top: 0, width: 500 }; },
    focus() { document.activeElement = this; },
    dispatchEvent() {},
  };
  document = {
    activeElement: canvas,
    querySelector() { return canvas; },
    createElement() { return input; },
    body: { append() {} },
    addEventListener(type, listener) { documentListeners.set(type, listener); },
  };

  const ime = terminalIme(document, () => {});
  ime.setTarget("1:2:3");
  documentListeners.get("pointerdown")();
  ime.position("1:2:3", 10, 20, 18, 13);
  assert.equal(document.activeElement, canvas);
  documentListeners.get("pointerup")();
  ime.position("1:2:3", 10, 20, 18, 13);
  assert.equal(document.activeElement, input);
});
