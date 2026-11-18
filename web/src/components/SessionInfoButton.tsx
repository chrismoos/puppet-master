import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";

/** How long the card waits after the pointer leaves before it closes, so it can be reached from the button. */
const HOVER_CLOSE_DELAY_MS = 150;
const CARD_GAP_PX = 4;

export type SessionInfoRow = { label: string; value: ReactNode };

/** An (i) button whose card shows while the pointer rests on it or keyboard focus is on it. */
export function SessionInfoButton({ title, rows }: { title: string; rows: SessionInfoRow[] }) {
  const buttonRef = useRef<HTMLButtonElement>(null);
  const closeTimer = useRef<number | undefined>(undefined);
  const [open, setOpen] = useState(false);
  const [anchor, setAnchor] = useState<{ top: number; right: number } | null>(null);

  useLayoutEffect(() => {
    if (!open) return;
    const place = () => {
      const rect = buttonRef.current?.getBoundingClientRect();
      if (rect) setAnchor({ top: rect.bottom + CARD_GAP_PX, right: window.innerWidth - rect.right });
    };
    place();
    window.addEventListener("resize", place);
    return () => window.removeEventListener("resize", place);
  }, [open]);

  useEffect(() => () => window.clearTimeout(closeTimer.current), []);

  const show = () => {
    window.clearTimeout(closeTimer.current);
    setOpen(true);
  };
  const hide = () => {
    window.clearTimeout(closeTimer.current);
    closeTimer.current = window.setTimeout(() => setOpen(false), HOVER_CLOSE_DELAY_MS);
  };

  return (
    <>
      <button
        ref={buttonRef}
        type="button"
        className="terminal-tabs-icon session-info-button"
        aria-label="Session info"
        aria-expanded={open}
        onMouseEnter={show}
        onMouseLeave={hide}
        onFocus={show}
        onBlur={hide}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <circle cx="8" cy="8" r="6" />
          <path d="M8 7.2v3.6M8 5.2v.01" />
        </svg>
      </button>
      {open && anchor && (
        <div
          className="session-info-card"
          role="tooltip"
          style={{ top: anchor.top, right: anchor.right }}
          onMouseEnter={show}
          onMouseLeave={hide}
        >
          <div className="session-info-title">{title}</div>
          <dl className="session-info-rows">
            {rows.map((row) => (
              <div className="session-info-row" key={row.label}>
                <dt>{row.label}</dt>
                <dd>{row.value}</dd>
              </div>
            ))}
          </dl>
        </div>
      )}
    </>
  );
}
