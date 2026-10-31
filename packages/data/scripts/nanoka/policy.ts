import { isValidEntityId } from "../../src/nanoka-identity.ts"
import type { SupportedLanguage } from "../../src/nanoka-identity.ts"
import type { SourcePolicy } from "./source.ts"
export type { SourcePolicy } from "./source.ts"
export {
  isValidEntityId,
  supportedLanguages,
} from "../../src/nanoka-identity.ts"
export type { SupportedLanguage } from "../../src/nanoka-identity.ts"
export const supportedEntityNames = [
  "character",
  "equipment",
  "weapon",
  "bangboo",
  "monster",
  "shiyu",
  "simul",
  "boss",
] as const
export type EntityName = (typeof supportedEntityNames)[number]
export type VersionSelection = "live" | "latest" | "version" | "interactive"

export interface NanokaManifest {
  zzz: {
    live: string
    latest: string
    available: string[]
  }
}

const maximumVersionLength = 128
const maximumAvailableVersions = 1000
const versionPattern = /^[A-Za-z0-9_][A-Za-z0-9_.+-]*$/u

export function validateManifest(value: unknown): NanokaManifest {
  if (!isPlainObject(value) || !isPlainObject(value.zzz)) {
    throw new Error("Nanoka manifest 缺少 zzz 对象")
  }

  const { live, latest, available } = value.zzz
  if (
    typeof live !== "string" ||
    typeof latest !== "string" ||
    !Array.isArray(available) ||
    available.some((version) => typeof version !== "string")
  ) {
    throw new Error("Nanoka manifest 缺少 live、latest 或 available 字段")
  }

  const versions = available as string[]
  if (versions.length > maximumAvailableVersions) {
    throw new Error(
      `Nanoka manifest 的 available 超过上限 ${maximumAvailableVersions}`,
    )
  }
  for (const version of [live, latest, ...versions]) {
    validateVersion(version)
  }
  if (versions.length === 0) {
    throw new Error("Nanoka manifest 的 available 不能为空")
  }
  if (new Set(versions).size !== versions.length) {
    throw new Error("Nanoka manifest 的 available 包含重复版本")
  }
  const normalizedVersions = versions.map((version) => version.toLowerCase())
  if (new Set(normalizedVersions).size !== normalizedVersions.length) {
    throw new Error("Nanoka manifest 的 available 包含大小写冲突版本")
  }
  if (!versions.includes(live) || !versions.includes(latest)) {
    throw new Error("Nanoka manifest 的 live 和 latest 必须包含在 available 中")
  }

  return { zzz: { live, latest, available: versions } }
}

export function validateVersion(version: string): string {
  if (version.length > maximumVersionLength || !versionPattern.test(version)) {
    throw new Error("版本号不安全")
  }
  return version
}

export function selectVersion(
  manifest: NanokaManifest,
  selection:
    | { channel: "live" | "latest"; version?: never }
    | { channel?: never; version: string },
): { version: string; selectedBy: VersionSelection } {
  if (selection.version !== undefined) {
    validateVersion(selection.version)
    if (!manifest.zzz.available.includes(selection.version)) {
      throw new Error(`版本不在 manifest available 中：${selection.version}`)
    }
    return { version: selection.version, selectedBy: "version" }
  }

  const version = manifest.zzz[selection.channel]
  if (!manifest.zzz.available.includes(version)) {
    throw new Error(
      `${selection.channel} 对应版本不在 manifest available 中：${version}`,
    )
  }
  return { version, selectedBy: selection.channel }
}

export function buildManifestUrl(policy: SourcePolicy): URL {
  return validateAllowedUrl(policy, new URL(policy.manifestUrl), "manifest")
}

export function buildEntityIndexUrl(
  policy: SourcePolicy,
  version: string,
  entity: EntityName,
): URL {
  validateVersion(version)
  return validateAllowedUrl(
    policy,
    new URL(
      `${encodeURIComponent(version)}/${entity}.json`,
      policy.staticDataBaseUrl,
    ),
    "data",
  )
}

export function buildEntityDetailUrl(
  policy: SourcePolicy,
  version: string,
  language: SupportedLanguage,
  entity: EntityName,
  entityId: string,
): URL {
  validateVersion(version)
  if (!policy.languages.includes(language))
    throw new Error(`不支持的语言：${language}`)
  if (!isValidEntityId(entityId)) throw new Error(`${entity} ID 无效`)
  return validateAllowedUrl(
    policy,
    new URL(
      `${encodeURIComponent(version)}/${language}/${entity}/${entityId}.json`,
      policy.staticDataBaseUrl,
    ),
    "data",
  )
}

export function validateAllowedUrl(
  policy: SourcePolicy,
  url: URL,
  kind: "manifest" | "data",
): URL {
  if (url.protocol !== "https:" || url.hostname !== policy.allowlist.host) {
    throw new Error(`URL 不在来源 allowlist 中：${url.href}`)
  }
  if (url.username || url.password || url.port || url.search || url.hash) {
    throw new Error(`URL 包含不允许的组成部分：${url.href}`)
  }
  const validPath =
    kind === "manifest"
      ? url.pathname === policy.allowlist.manifestPath
      : isAllowedDataPath(policy, url.pathname)
  if (!validPath) {
    throw new Error(`URL 路径不在来源 allowlist 中：${url.href}`)
  }
  return url
}

function isAllowedDataPath(policy: SourcePolicy, pathname: string): boolean {
  if (!pathname.startsWith(policy.allowlist.dataPathPrefix)) return false
  const relativePath = pathname.slice(policy.allowlist.dataPathPrefix.length)
  const segments = relativePath.split("/")
  let decodedSegments: string[]
  try {
    decodedSegments = segments.map((segment) => decodeURIComponent(segment))
  } catch {
    return false
  }
  if (decodedSegments.some((segment) => segment === "." || segment === "..")) {
    return false
  }

  if (decodedSegments.length === 2) {
    const [version, file] = decodedSegments
    return (
      version !== undefined &&
      isValidVersion(version) &&
      file !== undefined &&
      supportedEntityNames.some((entity) => file === `${entity}.json`)
    )
  }
  if (decodedSegments.length === 4) {
    const [version, language, entity, file] = decodedSegments
    return (
      version !== undefined &&
      isValidVersion(version) &&
      language !== undefined &&
      policy.languages.includes(language as SupportedLanguage) &&
      supportedEntityNames.includes(entity as EntityName) &&
      file !== undefined &&
      file.endsWith(".json") &&
      isValidEntityId(file.slice(0, -".json".length))
    )
  }
  return false
}

function isValidVersion(version: string): boolean {
  return version.length <= maximumVersionLength && versionPattern.test(version)
}

export function decodeUtf8Json(
  bytes: Uint8Array,
  description: string,
): unknown {
  let text: string
  try {
    text = new TextDecoder("utf-8", { fatal: true }).decode(bytes)
  } catch (error) {
    throw new Error(`${description} 不是有效 UTF-8`, { cause: error })
  }
  return parseJson(text, description)
}

export function parseJson(text: string, description: string): unknown {
  try {
    return JSON.parse(text) as unknown
  } catch (error) {
    throw new Error(`${description} 不是有效 JSON`, { cause: error })
  }
}

export function isPlainObject(
  value: unknown,
): value is Record<string, unknown> {
  return (
    typeof value === "object" &&
    value !== null &&
    !Array.isArray(value) &&
    (Object.getPrototypeOf(value) === Object.prototype ||
      Object.getPrototypeOf(value) === null)
  )
}

/** 从实体索引动态发现详情 ID；抓取与封存共用同一轻量检查。 */
export function discoverEntityIds(
  value: unknown,
  entity: EntityName,
  maximumRecords: number,
): string[] {
  if (!isPlainObject(value)) throw new Error(`${entity} 索引必须是普通对象`)
  const entries = Object.entries(value)
  if (entries.length === 0) throw new Error(`${entity} 索引不能为空`)
  if (entries.length > maximumRecords)
    throw new Error(
      `${entity} 记录数 ${entries.length} 超过单实体上限 ${maximumRecords}`,
    )
  for (const [entityId, summary] of entries) {
    if (!isValidEntityId(entityId))
      throw new Error(`${entity} 索引包含非法实体 ID`)
    if (!isPlainObject(summary))
      throw new Error(`${entity} 索引 ${entityId} 必须是普通对象`)
  }
  return entries
    .map(([entityId]) => entityId)
    .toSorted((left, right) => {
      const leftId = BigInt(left)
      const rightId = BigInt(right)
      return leftId < rightId ? -1 : leftId > rightId ? 1 : 0
    })
}

/** 详情文档的顶层轻量检查；抓取与封存共用同一错误语义。 */
export function assertPlainDetailDocument(
  value: unknown,
  description: string,
): Record<string, unknown> {
  if (!isPlainObject(value)) throw new Error(`${description}必须是普通对象`)
  return value
}
