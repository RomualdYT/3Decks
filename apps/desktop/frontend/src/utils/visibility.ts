// WebView2 can keep document.hidden false while its native window is minimized.
const visibilityEvent = "decks-visibilitychange";

export function setEditorVisible(visible: boolean) {
  const root = document.documentElement;
  if (root.hasAttribute("data-minimized") === !visible) return;
  root.toggleAttribute("data-minimized", !visible);
  document.dispatchEvent(new Event(visibilityEvent));
}

export function editorVisible() {
  return !document.hidden && !document.documentElement.hasAttribute("data-minimized");
}

/** Stop the timer completely while hidden and refresh once on return. */
export function pollWhileVisible(poll: () => void, delay: number, immediate = true) {
  let timer: number | undefined;
  const tick = () => {
    if (editorVisible()) poll();
  };
  const sync = () => {
    window.clearInterval(timer);
    if (editorVisible()) {
      if (immediate) poll();
      timer = window.setInterval(tick, delay);
    }
    immediate = true;
  };
  sync();
  document.addEventListener("visibilitychange", sync);
  document.addEventListener(visibilityEvent, sync);
  return () => {
    window.clearInterval(timer);
    document.removeEventListener("visibilitychange", sync);
    document.removeEventListener(visibilityEvent, sync);
  };
}
