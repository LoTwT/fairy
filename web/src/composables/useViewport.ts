import {
  computed,
  getCurrentInstance,
  getCurrentScope,
  onBeforeUnmount,
  onMounted,
  onScopeDispose,
  readonly,
  ref,
  type Ref,
} from 'vue'

/**
 * Matches Tailwind CSS v4's `md:` breakpoint (`--breakpoint-md: 48rem`) so JS
 * single-branch rendering stays strictly complementary to CSS responsive rules
 * at fractional viewports and non-16px root font sizes.
 */
export const DESKTOP_MD_MEDIA_QUERY = '(min-width: 48rem)'

export interface MediaQueryChangeEventLike {
  matches?: boolean
}

export type MediaQueryListener = (event?: MediaQueryChangeEventLike) => void

export interface MediaQueryListLike {
  matches: boolean
  addEventListener?: (type: 'change', listener: MediaQueryListener) => void
  removeEventListener?: (type: 'change', listener: MediaQueryListener) => void
  addListener?: (listener: MediaQueryListener) => void
  removeListener?: (listener: MediaQueryListener) => void
}

export type MatchMediaFn = (query: string) => MediaQueryListLike

function resolveMatchMediaFn(matchMediaFn?: MatchMediaFn | null): MatchMediaFn | null {
  if (typeof matchMediaFn === 'function') {
    return matchMediaFn
  }
  if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
    return window.matchMedia.bind(window)
  }
  return null
}

export function resolveMediaQueryMatches(
  query: string,
  matchMediaFn?: MatchMediaFn | null,
  fallbackMatches = false,
): boolean {
  const fn = resolveMatchMediaFn(matchMediaFn)
  if (!fn) {
    return fallbackMatches
  }
  try {
    return Boolean(fn(query)?.matches)
  } catch {
    return fallbackMatches
  }
}

export function subscribeMediaQuery(
  query: string,
  onChange: (matches: boolean) => void,
  matchMediaFn?: MatchMediaFn | null,
  fallbackMatches = false,
): { matches: boolean; stop: () => void } {
  const fn = resolveMatchMediaFn(matchMediaFn)
  if (!fn) {
    return {
      matches: fallbackMatches,
      stop: () => {},
    }
  }

  let mql: MediaQueryListLike
  try {
    mql = fn(query)
  } catch {
    return {
      matches: fallbackMatches,
      stop: () => {},
    }
  }

  const handler: MediaQueryListener = (event) => {
    const nextMatches =
      typeof event?.matches === 'boolean' ? event.matches : Boolean(mql.matches)
    onChange(nextMatches)
  }

  let stopped = false
  let detach: () => void = () => {}

  if (typeof mql.addEventListener === 'function') {
    mql.addEventListener('change', handler)
    detach = () => {
      mql.removeEventListener?.('change', handler)
    }
  } else if (typeof mql.addListener === 'function') {
    mql.addListener(handler)
    detach = () => {
      mql.removeListener?.(handler)
    }
  }

  return {
    matches: Boolean(mql.matches),
    stop: () => {
      if (stopped) return
      stopped = true
      detach()
    },
  }
}

export function useMediaQuery(
  query: string,
  matchMediaFn?: MatchMediaFn | null,
  fallbackMatches = false,
): Readonly<Ref<boolean>> {
  const matches = ref<boolean>(resolveMediaQueryMatches(query, matchMediaFn, fallbackMatches))

  if (getCurrentInstance()) {
    let stop: (() => void) | null = null
    onMounted(() => {
      const subscription = subscribeMediaQuery(
        query,
        (nextMatches) => {
          matches.value = nextMatches
        },
        matchMediaFn,
        fallbackMatches,
      )
      matches.value = subscription.matches
      stop = subscription.stop
    })
    onBeforeUnmount(() => {
      stop?.()
      stop = null
    })
  } else if (getCurrentScope()) {
    const subscription = subscribeMediaQuery(
      query,
      (nextMatches) => {
        matches.value = nextMatches
      },
      matchMediaFn,
      fallbackMatches,
    )
    matches.value = subscription.matches
    onScopeDispose(() => {
      subscription.stop()
    })
  }

  return readonly(matches)
}

export function useIsMobileViewport(
  matchMediaFn?: MatchMediaFn | null,
): Readonly<Ref<boolean>> {
  // Default to desktop (`true` for `min-width: 48rem`) when `window.matchMedia` is unavailable (SSR).
  const isDesktopMd = useMediaQuery(DESKTOP_MD_MEDIA_QUERY, matchMediaFn, true)
  return computed(() => !isDesktopMd.value)
}
