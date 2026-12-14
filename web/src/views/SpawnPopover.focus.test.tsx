// @vitest-environment jsdom
import { act } from "react";
import { create } from "@bufbuild/protobuf";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  BucketSchema,
  PermissionMode,
  ProjectSchema,
  WorkerSchema,
} from "@puppet-master/client-core/gen/pm/v1/pm_pb";
import { initialState, type AppState } from "@puppet-master/client-core/state/reducer";
import type { PmClient } from "@puppet-master/client-core/ws/client";
import { ClientContext } from "../state/hooks";
import { SpawnPopover } from "./SpawnPopover";

const state: AppState = {
  ...initialState,
  buckets: new Map([
    ["1", create(BucketSchema, { id: 1n, name: "BM", permissionMode: PermissionMode.DEFAULT })],
  ]),
  projects: new Map([[
    "2",
    create(ProjectSchema, {
      id: 2n,
      bucketId: 1n,
      name: "configurator",
      path: "/srv/configurator",
      allowedWorkerIds: [0n],
    }),
  ]]),
  workers: new Map([["0", create(WorkerSchema, { id: 0n, name: "lima", online: true })]]),
};

let root: Root;
let host: HTMLDivElement;

beforeEach(() => {
  vi.stubGlobal("fetch", () => new Promise(() => {}));
  Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});

afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
  vi.unstubAllGlobals();
});

async function renderOpen() {
  const client = { subscribe: () => () => {}, getState: () => state } as unknown as PmClient;
  await act(async () => {
    root.render(
      <ClientContext.Provider value={client}>
        <SpawnPopover
          open
          onToggle={() => {}}
          onClose={() => {}}
          onCreated={() => {}}
          triggerTitle="spawn here"
          target={{ kind: "bucket", bucketId: "1" }}
        />
      </ClientContext.Provider>,
    );
  });
}

// A canceled mousedown does not go on to click, which is what keeps the menu from opening again.
async function press(target: Element) {
  await act(async () => {
    const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    target.dispatchEvent(down);
    if (down.defaultPrevented) return;
    target.dispatchEvent(new MouseEvent("mouseup", { bubbles: true, cancelable: true }));
    target.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
  });
}

it("focuses the role dropdown when the card opens", async () => {
  await renderOpen();
  expect(document.activeElement?.getAttribute("data-chip")).toBe("role");
  expect(document.querySelector("[data-testid='spawn-model-profile']")).not.toBe(document.activeElement);
});

it("closes an open dropdown when the press misses it and leaves the card open", async () => {
  await renderOpen();
  const role = document.querySelector<HTMLButtonElement>('[data-chip="role"]')!;
  const project = document.querySelector<HTMLButtonElement>('[data-chip="project"]')!;
  const title = document.querySelector(".spawn-form-title")!;
  const caption = [...document.querySelectorAll(".field-label")].find((label) => label.textContent === "Role")!;

  await press(role);
  expect(document.querySelector(".spawn-chip-menu")).not.toBeNull();

  await press(title);
  expect(document.querySelector(".spawn-chip-menu")).toBeNull();
  expect(document.querySelector(".spawn-pop")).not.toBeNull();

  await press(role);
  await press(project);
  expect(project.getAttribute("aria-expanded")).toBe("false");
  expect(document.querySelector(".spawn-chip-menu")).toBeNull();

  await press(role);
  await press(caption);
  expect(document.querySelector(".spawn-chip-menu")).toBeNull();
  expect(document.querySelector(".spawn-pop")).not.toBeNull();
});
