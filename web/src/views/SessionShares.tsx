import { type MouseEvent, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { SessionForward } from "@puppet-master/client-core/gen/pm/v1/pm_pb";
import { formatAgo } from "@puppet-master/client-core/format";

/** The middle mouse button in a MouseEvent. The right button is left to the browser so its context menu can copy the link. */
const MIDDLE_BUTTON = 1;
const MENU_GAP_PX = 6;

export function shareName(forward: Pick<SessionForward, "label" | "sourcePath" | "workerPort">): string {
  return forward.label || forward.sourcePath || `port ${forward.workerPort}`;
}

/** The menu's status line for a share: what it serves and how old it is, or why it is down. */
export function shareDetail(forward: Pick<SessionForward, "sourcePath" | "workerPort" | "targetReachable" | "createdAtUnixMs">, now: number): string {
  if (forward.targetReachable === false) return forward.sourcePath ? "not being served" : "not running";
  const kind = forward.sourcePath ? "folder" : `port ${forward.workerPort}`;
  return `${kind} · ${formatAgo(now - Number(forward.createdAtUnixMs))}`;
}

/** The "more" control's text: how many shares the menu holds beyond the newest one. */
export function moreSharesLabel(count: number): string {
  return count > 1 ? `${count - 1} more` : "";
}

function ShareIcon({ folder }: { folder: boolean }) {
  return (
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <path d={folder ? "M2 4.5h4l1.5 1.5H14v6.5H2z" : "M6 3.5h6.5V10M12.5 3.5L4 12"} />
    </svg>
  );
}

/**
 * The tab bar's share control: the newest share as a link, and a menu of
 * every share, newest first, each with its status, a copy and a close.
 */
export function SessionShares({
  forwards,
  now,
  onOpen,
  onClose,
}: {
  /** Newest first. */
  forwards: readonly SessionForward[];
  now: number;
  onOpen: (event: MouseEvent, forward: SessionForward) => void;
  onClose: (forward: SessionForward) => void;
}) {
  const [menuOpen, setMenuOpen] = useState(false);
  const [anchor, setAnchor] = useState<{ top: number; right: number } | null>(null);
  const toggleRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const newest = forwards[0];

  useLayoutEffect(() => {
    if (!menuOpen) return;
    const place = () => {
      const rect = toggleRef.current?.getBoundingClientRect();
      if (rect) setAnchor({ top: rect.bottom + MENU_GAP_PX, right: window.innerWidth - rect.right });
    };
    place();
    window.addEventListener("resize", place);
    return () => window.removeEventListener("resize", place);
  }, [menuOpen]);

  useEffect(() => {
    if (!menuOpen) return;
    const onPointer = (event: PointerEvent) => {
      const target = event.target as Node;
      if (!menuRef.current?.contains(target) && !toggleRef.current?.contains(target)) setMenuOpen(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setMenuOpen(false);
    };
    window.addEventListener("pointerdown", onPointer);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("pointerdown", onPointer);
      window.removeEventListener("keydown", onKey);
    };
  }, [menuOpen]);

  useEffect(() => {
    if (forwards.length === 0) setMenuOpen(false);
  }, [forwards.length]);

  if (!newest) return null;
  const more = moreSharesLabel(forwards.length);

  const link = (forward: SessionForward, className: string) =>
    forward.url ? (
      <a
        className={className}
        href={forward.url}
        target="_blank"
        rel="noreferrer"
        title={forward.sourcePath ? `${forward.sourcePath} at ${forward.url}` : forward.url}
        onClick={(event) => onOpen(event, forward)}
        onAuxClick={(event) => {
          if (event.button === MIDDLE_BUTTON) onOpen(event, forward);
        }}
      >
        <ShareIcon folder={Boolean(forward.sourcePath)} />
        <span className="session-share-name">{shareName(forward)}</span>
      </a>
    ) : (
      <span className={`${className} is-unbound`} title={forward.sourcePath || "unbound"}>
        <ShareIcon folder={Boolean(forward.sourcePath)} />
        <span className="session-share-name">{shareName(forward)}</span>
      </span>
    );

  return (
    <>
      <span className="session-shares-divider" aria-hidden="true" />
      <span className="session-shares">
        {link(newest, `session-share-link ${newest.targetReachable === false ? "is-down" : ""}`)}
        <button
          ref={toggleRef}
          type="button"
          className={`session-shares-more ${menuOpen ? "active" : ""}`}
          aria-label={more ? `${more} shares` : "Share options"}
          aria-expanded={menuOpen}
          aria-haspopup="menu"
          onClick={() => setMenuOpen((open) => !open)}
        >
          {more}
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4.5 6.5L8 10l3.5-3.5" /></svg>
        </button>
      </span>
      {menuOpen && anchor && (
        <div ref={menuRef} className="session-shares-menu" role="menu" style={{ top: anchor.top, right: anchor.right }}>
          <div className="session-shares-menu-head">
            <span>shared from this session</span>
            <span>{forwards.length}</span>
          </div>
          {forwards.map((forward) => {
            const down = forward.targetReachable === false;
            return (
              <div className={`session-shares-row ${down ? "is-down" : ""}`} key={forward.id.toString()} role="menuitem">
                <span className={`session-shares-status ${down ? "is-down" : ""}`} aria-hidden="true" />
                {link(forward, "session-shares-row-link")}
                <span className="session-shares-detail">{shareDetail(forward, now)}</span>
                {forward.url && (
                  <button
                    type="button"
                    className="session-shares-action"
                    aria-label={`Copy link to ${shareName(forward)}`}
                    title="Copy link"
                    onClick={() => void navigator.clipboard?.writeText(forward.url)}
                  >
                    <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M5.5 5.5h7v7h-7zM3.5 10.5v-7h7" /></svg>
                  </button>
                )}
                <button
                  type="button"
                  className="session-shares-action is-close"
                  aria-label={`Stop sharing ${shareName(forward)}`}
                  title={forward.sourcePath ? "Stop sharing this directory" : "Close this forward"}
                  onClick={() => onClose(forward)}
                >
                  <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4.5 4.5l7 7M11.5 4.5l-7 7" /></svg>
                </button>
              </div>
            );
          })}
        </div>
      )}
    </>
  );
}
