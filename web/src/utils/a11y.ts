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

export interface SelectionContainerLike<TNode = Node> {
  contains: (node: TNode | null) => boolean
}

export interface SelectionRangeLike<TNode = Node> {
  collapsed?: boolean
  commonAncestorContainer?: TNode | null
  startContainer?: TNode | null
  endContainer?: TNode | null
  intersectsNode?: (node: TNode) => boolean
  toString?: () => string
}

export interface TextSelectionLike<TNode = Node> {
  isCollapsed: boolean
  anchorNode?: TNode | null
  focusNode?: TNode | null
  rangeCount?: number
  getRangeAt?: (index: number) => SelectionRangeLike<TNode> | null
  toString: () => string
}

function containsSelectionNode<TNode>(
  container: SelectionContainerLike<TNode>,
  node: TNode | null | undefined,
): boolean {
  if (node == null) return false
  try {
    return container.contains(node)
  } catch {
    return false
  }
}

function isRangeNonCollapsedWithText<TNode>(range: SelectionRangeLike<TNode>): boolean {
  if (range.collapsed === true) {
    return false
  }
  const hasCustomToString =
    typeof range.toString === 'function' && range.toString !== Object.prototype.toString
  if (hasCustomToString) {
    try {
      return range.toString!().trim().length > 0
    } catch {
      return false
    }
  }
  return range.collapsed === false
}

function doesRangeIntersectContainer<TNode>(
  container: TNode & SelectionContainerLike<TNode>,
  range: SelectionRangeLike<TNode>,
): boolean {
  if (typeof range.intersectsNode === 'function') {
    try {
      if (range.intersectsNode(container)) {
        return true
      }
    } catch {
      // Fall back to container node containment checks below
    }
  }
  return (
    containsSelectionNode(container, range.startContainer) ||
    containsSelectionNode(container, range.endContainer) ||
    containsSelectionNode(container, range.commonAncestorContainer)
  )
}

export function hasNonCollapsedTextSelectionWithin<TNode = Node>(
  container: (TNode & SelectionContainerLike<TNode>) | null | undefined,
  selection: TextSelectionLike<TNode> | null | undefined,
): boolean {
  if (!container || !selection || selection.isCollapsed) {
    return false
  }
  const selectedText = typeof selection.toString === 'function' ? selection.toString() : ''
  if (selectedText.trim().length === 0) {
    return false
  }
  const hasRangeApi =
    typeof selection.getRangeAt === 'function' &&
    typeof selection.rangeCount === 'number' &&
    selection.rangeCount > 0
  if (hasRangeApi) {
    let inspectedAnyRange = false
    for (let i = 0; i < selection.rangeCount!; i += 1) {
      let range: SelectionRangeLike<TNode> | null = null
      try {
        range = selection.getRangeAt!(i)
      } catch {
        continue
      }
      if (!range) continue
      inspectedAnyRange = true
      if (
        isRangeNonCollapsedWithText(range) &&
        doesRangeIntersectContainer(container, range)
      ) {
        return true
      }
    }
    if (inspectedAnyRange) {
      return false
    }
  }
  return (
    containsSelectionNode(container, selection.anchorNode) ||
    containsSelectionNode(container, selection.focusNode)
  )
}
