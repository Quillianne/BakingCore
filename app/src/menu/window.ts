import type { MenuView, SceneId } from "../lib/types";

/** What the window understands, see `Asked` in `overlay/src/page.rs`. */
type Asked = { type: "ready" } | { type: "edit" } | { type: "choose"; scene: SceneId | null };

declare global {
  interface Window {
    /** Added by the window that shows this page. */
    ipc?: { postMessage(text: string): void };
    /** Called by the window whenever the content changes. */
    offer?: (view: MenuView) => void;
  }
}

export function ask(asked: Asked) {
  window.ipc?.postMessage(JSON.stringify(asked));
}

export function follow(action: (view: MenuView) => void) {
  window.offer = action;
  ask({ type: "ready" });
}
