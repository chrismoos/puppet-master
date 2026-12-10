export function pagePanes(document) {
  const frames = new Map();
  let visible = new Set();

  function hide(frame) {
    if (document.activeElement === frame)
      document.querySelector("canvas")?.focus();
    frame.style.visibility = "hidden";
  }

  return {
    sync(retained, shown) {
      const keep = new Set(retained);
      visible = new Set(shown);
      for (const [url, frame] of frames) {
        if (!keep.has(url)) {
          hide(frame);
          frame.remove();
          frames.delete(url);
        } else if (!visible.has(url)) {
          hide(frame);
        }
      }
    },

    position(url, title, x, y, width, height) {
      if (!visible.has(url)) return;
      let frame = frames.get(url);
      if (width <= 0 || height <= 0) {
        if (frame) hide(frame);
        return;
      }
      const canvas = document.querySelector("canvas");
      if (!canvas) return;
      if (!frame) {
        frame = document.createElement("iframe");
        frame.setAttribute("sandbox", "allow-scripts allow-forms");
        frame.referrerPolicy = "no-referrer";
        frame.src = url;
        Object.assign(frame.style, {
          position: "fixed",
          border: "0",
          zIndex: "1",
        });
        document.body.append(frame);
        frames.set(url, frame);
      }
      const canvasBounds = canvas.getBoundingClientRect();
      frame.title = title;
      frame.style.left = `${canvasBounds.left + x}px`;
      frame.style.top = `${canvasBounds.top + y}px`;
      frame.style.width = `${width}px`;
      frame.style.height = `${height}px`;
      frame.style.visibility = "visible";
    },
  };
}
