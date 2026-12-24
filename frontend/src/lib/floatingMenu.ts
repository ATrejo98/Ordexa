export interface TriggerRectLike {
  left: number;
  top: number;
  bottom: number;
  width: number;
}

export interface ViewportMetrics {
  width: number;
  height: number;
  offsetTop: number;
  windowInnerHeight: number;
}

export interface FloatingMenuLayoutOptions {
  minWidth?: number;
  maxPanelHeight?: number;
  hasSearch?: boolean;
  preferredMinSpaceBelow?: number;
}

export interface FloatingMenuLayout {
  style: string;
  listMaxHeight: number;
  openUpward: boolean;
}

export const FLOATING_SELECT_OPEN_EVENT = 'ordexa-floating-select-opened';

export function readViewportMetrics(): ViewportMetrics {
  if (typeof window === 'undefined') {
    return { width: 1024, height: 768, offsetTop: 0, windowInnerHeight: 768 };
  }
  const vv = window.visualViewport;
  return {
    width: vv?.width ?? window.innerWidth,
    height: vv?.height ?? window.innerHeight,
    offsetTop: vv?.offsetTop ?? 0,
    windowInnerHeight: window.innerHeight,
  };
}

export function isCoarsePointerDevice(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return false;
  }
  return window.matchMedia('(pointer: coarse)').matches;
}

export function isWidthStableResize(prevWidth: number, nextWidth: number): boolean {
  return Math.abs(nextWidth - prevWidth) <= 2;
}

export function shouldIgnoreScrollClose(opts: {
  isWithinMenu: boolean;
  openedAgoMs: number;
  searchFocused: boolean;
  isCoarsePointer: boolean;
}): boolean {
  if (opts.isWithinMenu || opts.searchFocused || opts.isCoarsePointer) {
    return true;
  }
  return opts.openedAgoMs < 450;
}

export function computeFloatingMenuLayout(
  triggerRect: TriggerRectLike,
  viewport: ViewportMetrics,
  options?: FloatingMenuLayoutOptions
): FloatingMenuLayout {
  const minWidth = options?.minWidth ?? 220;
  const maxPanelHeight = options?.maxPanelHeight ?? 320;
  const searchHeaderHeight = options?.hasSearch ? 52 : 0;
  const preferredMinSpaceBelow = options?.preferredMinSpaceBelow ?? 185;

  const safeWidth = Math.max(200, viewport.width);
  const menuWidth = Math.min(safeWidth - 16, Math.max(triggerRect.width, minWidth));
  const maxLeft = Math.max(8, safeWidth - menuWidth - 8);
  const left = Math.round(Math.max(8, Math.min(triggerRect.left, maxLeft)));

  const visibleTop = Math.max(0, viewport.offsetTop);
  const visibleBottom = visibleTop + Math.max(160, viewport.height);
  const spaceBelow = visibleBottom - triggerRect.bottom - 8;
  const spaceAbove = triggerRect.top - visibleTop - 8;

  const openUpward = spaceBelow < preferredMinSpaceBelow && spaceAbove > spaceBelow;
  const availSpace = Math.max(
    116,
    Math.min(maxPanelHeight, openUpward ? spaceAbove : spaceBelow)
  );
  const listMaxHeight = Math.max(72, Math.round(availSpace - searchHeaderHeight - 8));

  const style = openUpward
    ? `position:fixed; left:${left}px; bottom:${Math.round(Math.max(8, viewport.windowInnerHeight - triggerRect.top + 4))}px; width:${Math.round(menuWidth)}px; max-height:${Math.round(availSpace)}px; z-index:9999;`
    : `position:fixed; left:${left}px; top:${Math.round(Math.max(visibleTop + 6, triggerRect.bottom + 4))}px; width:${Math.round(menuWidth)}px; max-height:${Math.round(availSpace)}px; z-index:9999;`;

  return {
    style,
    listMaxHeight,
    openUpward,
  };
}

export function portalToBody(node: HTMLElement): { destroy: () => void } {
  if (typeof document !== 'undefined' && document.body && node.parentElement !== document.body) {
    document.body.appendChild(node);
  }
  return {
    destroy() {
      if (node.parentNode) {
        node.parentNode.removeChild(node);
      }
    },
  };
}
