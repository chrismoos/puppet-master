export function terminalIme(document, commit) {
  let target = "";
  let compositionTarget = "";
  let input;
  let completedText = "";
  let pointerHeld = false;
  // Moving focus off the canvas reads as the window losing focus, which ends
  // a divider drag, so the input waits for the pointer to be released.
  document.addEventListener?.("pointerdown", () => { pointerHeld = true; }, true);
  for (const type of ["pointerup", "pointercancel"])
    document.addEventListener?.(type, () => { pointerHeld = false; }, true);

  function clear() {
    compositionTarget = "";
    if (input) {
      input.value = "";
      input.style.opacity = "0";
    }
  }

  function createInput(canvas) {
    const element = document.createElement("textarea");
    element.setAttribute("aria-label", "Terminal input");
    element.tabIndex = -1;
    element.autocomplete = "off";
    element.autocapitalize = "off";
    element.spellcheck = false;
    element.rows = 1;
    Object.assign(element.style, {
      position: "fixed", padding: "0", border: "0", resize: "none",
      background: "Canvas", color: "CanvasText", fontFamily: "monospace",
      outline: "none", opacity: "0", pointerEvents: "none", zIndex: "1",
    });

    element.addEventListener("compositionstart", () => {
      compositionTarget = target;
      element.style.opacity = "1";
    });
    element.addEventListener("compositionend", (event) => {
      const owner = compositionTarget;
      clear();
      completedText = event.data ?? "";
      if (owner && owner === target && completedText) commit(owner, completedText);
    });
    // Keys reach the canvas through this input, so its focus is the canvas's
    // focus to the window, whose focus events come from the canvas alone.
    element.addEventListener("focus", () => canvas.dispatchEvent(new FocusEvent("focus")));
    element.addEventListener("blur", (event) => {
      clear();
      if (event?.relatedTarget !== canvas) canvas.dispatchEvent(new FocusEvent("blur"));
    });
    element.addEventListener("input", (event) => {
      if (event.isComposing || compositionTarget) return;
      if (event.inputType === "insertText" && event.data && target && event.data !== completedText)
        commit(target, event.data);
      completedText = "";
      element.value = "";
    });
    for (const type of ["keydown", "keyup"]) {
      element.addEventListener(type, (event) => {
        if (compositionTarget || event.isComposing || event.keyCode === 229
          || event.key === "Process" || event.key === "Dead") return;
        if (type === "keydown") completedText = "";
        event.preventDefault();
        canvas.dispatchEvent(new KeyboardEvent(type, {
          bubbles: true, cancelable: true, key: event.key, code: event.code,
          location: event.location, repeat: event.repeat, altKey: event.altKey,
          ctrlKey: event.ctrlKey, metaKey: event.metaKey, shiftKey: event.shiftKey,
        }));
      });
    }
    document.body.append(element);
    return element;
  }

  return {
    setTarget(next) {
      if (target === next) return;
      const composing = Boolean(compositionTarget);
      target = next;
      clear();
      if (input && document.activeElement === input && (!target || composing))
        document.querySelector("canvas")?.focus({ preventScroll: true });
    },

    position(owner, x, y, height, font) {
      if (!target || target !== owner) return;
      const canvas = document.querySelector("canvas");
      if (!canvas) return;
      const bounds = canvas.getBoundingClientRect();
      input ??= createInput(canvas);
      input.style.left = `${bounds.left + x}px`;
      input.style.top = `${bounds.top + y}px`;
      input.style.height = `${height}px`;
      input.style.fontSize = `${font}px`;
      input.style.width = `${Math.max(1, Math.min(240, bounds.width - x))}px`;
      if (document.activeElement === canvas && !pointerHeld) input.focus({ preventScroll: true });
    },
  };
}
