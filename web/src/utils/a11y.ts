export const IMPORT_MODAL_FALLBACK_TRIGGER_ID = 'topbar-import-trigger'

export const FOCUSABLE_SELECTOR = [
  'a[href]',
  'area[href]',
  'button:not([disabled])',
  'input:not([disabled]):not([type="hidden"])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  'summary',
  '[tabindex]:not([tabindex="-1"])',
].join(', ')

export interface FocusTargetLike {
  isConnected: boolean
  disabled?: boolean
  hasAttribute?: (name: string) => boolean
  getAttribute?: (name: string) => string | null
  closest?: (selector: string) => unknown
  getClientRects?: () => { length: number }
  focus: () => void
}

export interface RestoreFocusOptions {
  getActiveElement?: () => unknown
}

export function isFocusableElementVisible(element: HTMLElement): boolean {
  if (!element.isConnected) return false
  if (element.hasAttribute('disabled') || element.getAttribute('aria-disabled') === 'true') {
    return false
  }
  if (element.closest('[hidden], [inert], [aria-hidden="true"]')) {
    return false
  }
  if (typeof window !== 'undefined' && typeof window.getComputedStyle === 'function') {
    const style = window.getComputedStyle(element)
    if (style.display === 'none' || style.visibility === 'hidden') {
      return false
    }
  }
  if (typeof element.getClientRects === 'function' && element.getClientRects().length === 0) {
    return false
  }
  return true
}

export function getFocusableElements(container: HTMLElement | null): HTMLElement[] {
  if (!container) return []
  return Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)).filter(
    isFocusableElementVisible,
  )
}

export function resolveTabTrapTarget<T>(
  focusables: readonly T[],
  activeElement: T | null,
  shiftKey: boolean,
): T | null {
  if (focusables.length === 0) return null
  const first = focusables[0]
  const last = focusables[focusables.length - 1]
  const currentIndex = activeElement === null ? -1 : focusables.indexOf(activeElement)

  if (currentIndex === -1) {
    return shiftKey ? last : first
  }
  if (shiftKey && currentIndex === 0) {
    return last
  }
  if (!shiftKey && currentIndex === focusables.length - 1) {
    return first
  }
  return null
}

export function canRestoreFocus(element: FocusTargetLike | null): element is FocusTargetLike {
  if (!element || !element.isConnected) return false
  if (element.disabled) return false
  if (element.hasAttribute?.('disabled')) return false
  if (element.getAttribute?.('aria-disabled') === 'true') return false
  if (element.hasAttribute?.('hidden') || element.hasAttribute?.('inert')) return false
  if (element.closest?.('[hidden], [inert], [aria-hidden="true"]')) return false
  if (
    typeof HTMLElement !== 'undefined' &&
    element instanceof HTMLElement &&
    typeof window !== 'undefined' &&
    typeof window.getComputedStyle === 'function'
  ) {
    const style = window.getComputedStyle(element)
    if (style.display === 'none' || style.visibility === 'hidden') {
      return false
    }
  }
  if (typeof element.getClientRects === 'function' && element.getClientRects().length === 0) {
    return false
  }
  return true
}

export function restoreFocusSafely(
  element: FocusTargetLike | null,
  options?: RestoreFocusOptions,
): boolean {
  if (!canRestoreFocus(element)) return false
  element.focus()
  if (options?.getActiveElement) {
    return options.getActiveElement() === element
  }
  if (
    typeof document !== 'undefined' &&
    typeof Element !== 'undefined' &&
    element instanceof Element
  ) {
    return document.activeElement === element
  }
  return true
}

export type FocusFallbackCandidate = FocusTargetLike | null | (() => FocusTargetLike | null)

export function restoreFocusWithFallback(
  primary: FocusTargetLike | null,
  fallbacks: readonly FocusFallbackCandidate[],
  options?: RestoreFocusOptions,
): boolean {
  if (restoreFocusSafely(primary, options)) {
    return true
  }
  for (const candidate of fallbacks) {
    const resolved = typeof candidate === 'function' ? candidate() : candidate
    if (resolved && resolved !== primary && restoreFocusSafely(resolved, options)) {
      return true
    }
  }
  return false
}

export function shouldCloseDisclosureOnFocusMove<T>(
  isOpen: boolean,
  nextTarget: T | null,
  containsTarget: (target: T) => boolean,
): boolean {
  if (!isOpen || nextTarget === null) return false
  return !containsTarget(nextTarget)
}

export function resolveHorizontalTabKeyIndex(
  key: string,
  currentIndex: number,
  count: number,
): number | null {
  if (count <= 0) return null
  switch (key) {
    case 'ArrowRight':
      return (currentIndex + 1) % count
    case 'ArrowLeft':
      return (currentIndex - 1 + count) % count
    case 'Home':
      return 0
    case 'End':
      return count - 1
    default:
      return null
  }
}

export function measureStickyOffsetPx(rawHeight: number, fallbackPx = 56): number {
  if (!Number.isFinite(rawHeight) || rawHeight <= 0) {
    return fallbackPx
  }
  return Math.ceil(rawHeight)
}
