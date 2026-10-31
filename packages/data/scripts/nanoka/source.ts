import type { SupportedLanguage } from "../../src/nanoka-identity.ts"

/** Nanoka ZZZ 来源配置的唯一事实来源；抓取与快照命令直接使用本常量。 */
export interface SourcePolicy {
  sourceId: string
  game: "zzz"
  manifestUrl: string
  staticDataBaseUrl: string
  allowlist: {
    host: string
    manifestPath: string
    dataPathPrefix: string
  }
  languages: SupportedLanguage[]
  requestPolicy: {
    maxConcurrency: number
    minimumStartIntervalMs: number
    timeoutMs: number
    maximumAttempts: number
    retryableStatuses: number[]
    initialRetryDelayMs: number
    maximumRetryDelayMs: number
    maximumResponseBytes: number
  }
  fetchLimits: {
    maximumRecordsPerEntity: number
    maximumAssetsPerRun: number
    maximumBytesPerRun: number
  }
  userAgent: string
}

export const nanokaSourcePolicy: SourcePolicy = {
  sourceId: "nanoka-zzz",
  game: "zzz",
  manifestUrl: "https://static.nanoka.cc/manifest.json",
  staticDataBaseUrl: "https://static.nanoka.cc/zzz/",
  allowlist: {
    host: "static.nanoka.cc",
    manifestPath: "/manifest.json",
    dataPathPrefix: "/zzz/",
  },
  languages: ["zh", "en"],
  requestPolicy: {
    maxConcurrency: 2,
    minimumStartIntervalMs: 250,
    timeoutMs: 30000,
    maximumAttempts: 3,
    retryableStatuses: [429, 502, 503, 504],
    initialRetryDelayMs: 250,
    maximumRetryDelayMs: 30000,
    maximumResponseBytes: 16777216,
  },
  fetchLimits: {
    maximumRecordsPerEntity: 10000,
    maximumAssetsPerRun: 25000,
    maximumBytesPerRun: 268435456,
  },
  userAgent: "fairy-data-source/0.2 (+https://github.com/LoTwT/fairy)",
}

/** 2026-07-26 观测的上游内容信号；仅记录复核结论，不参与请求。 */
export const nanokaContentSignals = {
  observedAt: "2026-07-26",
  search: "yes",
  use: "reference",
  aiTrain: "no",
} as const

/** 缓存只保留在本机：不提交、不发布，再分发前必须重新复核上游政策。 */
export const nanokaCachePolicy = {
  localCache: true,
  commitCachedResponses: false,
  publishCachedResponses: false,
  redistributionRequiresReview: true,
} as const
