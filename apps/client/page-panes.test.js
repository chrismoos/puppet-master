import assert from "node:assert/strict";
import test from "node:test";
import { pagePanes } from "./web/page-panes.js";

test("frames are sandboxed, retain state while hidden, and are removed when detached", () => {
  const frames = new Set();
  const document = {
    querySelector(selector) {
      assert.equal(selector, "canvas");
      return { getBoundingClientRect: () => ({ left: 5, top: 10 }) };
    },
    createElement(tag) {
      assert.equal(tag, "iframe");
      return {
        style: {},
        setAttribute(key, value) { this[key] = value; },
        remove() { frames.delete(this); },
      };
    },
    body: { append: (frame) => frames.add(frame) },
  };
  const panes = pagePanes(document);
  const url = "https://controller.test/pane-pages/token/?v=2";

  panes.position(url, "Report", 15, 20, 300, 200);
  assert.equal(frames.size, 0);
  panes.sync([url], [url]);
  panes.position(url, "Report", 15, 20, 300, 200);
  const [frame] = frames;
  assert.equal(frame.sandbox, "allow-scripts allow-forms");
  assert.equal(frame.referrerPolicy, "no-referrer");
  assert.equal(frame.title, "Report");
  assert.equal(frame.src, url);
  assert.deepEqual([frame.style.left, frame.style.top, frame.style.width, frame.style.height], ["20px", "30px", "300px", "200px"]);

  frame.state = "page already initialized";
  panes.sync([url], []);
  assert.equal(frame.style.visibility, "hidden");
  assert.equal(frame.style.width, "300px");
  assert.equal(frames.size, 1);
  panes.position(url, "Report", 0, 0, 400, 400);
  assert.equal(frame.style.visibility, "hidden");
  panes.sync([url], [url]);
  assert.equal(frame.style.visibility, "hidden");
  panes.position(url, "Report", 15, 20, 350, 200);
  assert.equal(frame.style.visibility, "visible");
  assert.equal(frames.size, 1);
  assert.equal(frame.style.width, "350px");
  assert.equal([...frames][0].state, "page already initialized");

  panes.position(url, "Report", 0, 0, 0, 0);
  panes.sync([url], [url]);
  assert.equal(frame.style.visibility, "hidden");
  panes.sync([], []);
  assert.equal(frames.size, 0);
});
