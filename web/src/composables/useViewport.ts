import {
  getCurrentInstance,
  getCurrentScope,
  onBeforeUnmount,
  onMounted,
  onScopeDispose,
  readonly,
  ref,
  type Ref,
} from 'vue'

export const MOBILE_VIEWPORT_MEDIA_QUERY = '(max-width: 767px)'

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
): boolean {
  const fn = resolveMatchMediaFn(matchMediaFn)
  if (!fn) {
    return false
  }
  try {
    return Boolean(fn(query)?.matches)
  } catch {
    return false
  }
}

export function subscribeMediaQuery(
  query: string,
  onChange: (matches: boolean) => void,
  matchMediaFn?: MatchMediaFn | null,
): { matches: boolean; stop: () => void } {
  const fn = resolveMatchMediaFn(matchMediaFn)
  if (!fn) {
    return {
      matches: false,
      stop: () => {},
    }
  }

  let mql: MediaQueryListLike
  try {
    mql = fn(query)
  } catch {
    return {
      matches: false,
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
): Readonly<Ref<boolean>> {
  const matches = ref<boolean>(resolveMediaQueryMatches(query, matchMediaFn))

  if (getCurrentInstance()) {
    let stop: (() => void) | null = null
    onMounted(() => {
      const subscription = subscribeMediaQuery(
        query,
        (nextMatches) => {
          matches.value = nextMatches
        },
        matchMediaFn,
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
  return useMediaQuery(MOBILE_VIEWPORT_MEDIA_QUERY, matchMediaFn)
}
