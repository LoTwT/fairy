import { createHash, randomUUID } from "node:crypto"
import {
  lstat,
  readFile,
  readdir,
  rename,
  rm,
  writeFile,
} from "node:fs/promises"
import { dirname, join } from "node:path"
import { fileURLToPath } from "node:url"
import {
  assertPlainDetailDocument,
  decodeUtf8Json,
  discoverEntityIds,
  isPlainObject,
  supportedEntityNames,
  supportedLanguages,
  validateManifest,
  validateVersion,
  type EntityName,
} from "./policy.ts"
import { nanokaSourcePolicy } from "./source.ts"

export const nanokaSnapshotFormat = "fairy-nanoka-snapshot/v1"
export const nanokaSnapshotFileName = "snapshot.json"

const scriptDirectory = dirname(fileURLToPath(import.meta.url))
const packageDirectory = join(scriptDirectory, "..", "..")
export const rawNanokaCacheDirectory = join(packageDirectory, "raw", "nanoka")

export interface SnapshotFileEntry {
  path: string
  sha256: string
  bytes: number
}

interface SnapshotManifestBase {
  format: typeof nanokaSnapshotFormat
  sourceId: string
  version: string
  upstreamManifestSha256: string
  languages: string[]
  entities: EntityName[]
  files: SnapshotFileEntry[]
  snapshotId: string
}

export type SnapshotProvenance =
  | { origin: "fetch"; capturedAt: string }
  | { origin: "seal"; sealedAt: string }

export type SnapshotManifest = SnapshotManifestBase & SnapshotProvenance

export interface SnapshotSummary {
  version: string
  snapshotId: string
  fileCount: number
  snapshotDirectory: string
}

export function sha256Hex(bytes: Uint8Array): string {
  return createHash("sha256").update(bytes).digest("hex")
}

/**
 * snapshotId 只由数据文件（实体索引与各语言详情）决定，排除全局上游清单
 * `manifest.json`：后者包含 live、latest、available，会随任意新版本发布而变化。
 * 剩余文件按路径升序（ASCII）排列，每项写成 `${sha256} ${bytes} ${path}\n`，
 * 全部 UTF-8 拼接后取 sha256。`manifest.json` 仍保留在 files 中并照常校验。
 */
export function computeSnapshotId(files: readonly SnapshotFileEntry[]): string {
  const canonical = files
    .filter((file) => file.path !== "manifest.json")
    .toSorted(compareSnapshotPaths)
    .map((file) => `${file.sha256} ${file.bytes} ${file.path}\n`)
    .join("")
  return sha256Hex(new TextEncoder().encode(canonical))
}

export function createSnapshotManifest(options: {
  version: string
  upstreamManifestSha256: string
  languages: readonly string[]
  entities: readonly EntityName[]
  files: readonly SnapshotFileEntry[]
  provenance: SnapshotProvenance
}): SnapshotManifest {
  const files = options.files
    .map((file) => ({
      path: file.path,
      sha256: file.sha256,
      bytes: file.bytes,
    }))
    .toSorted(compareSnapshotPaths)
  return {
    format: nanokaSnapshotFormat,
    sourceId: nanokaSourcePolicy.sourceId,
    version: options.version,
    upstreamManifestSha256: options.upstreamManifestSha256,
    ...options.provenance,
    languages: [...options.languages],
    entities: [...options.entities],
    files,
    snapshotId: computeSnapshotId(files),
  }
}

export async function writeSnapshotManifest(
  snapshotDirectory: string,
  manifest: SnapshotManifest,
): Promise<void> {
  const path = join(snapshotDirectory, nanokaSnapshotFileName)
  const temporaryPath = `${path}.tmp-${process.pid}-${randomUUID()}`
  const bytes = new TextEncoder().encode(
    `${JSON.stringify(manifest, null, 2)}\n`,
  )
  try {
    await writeFile(temporaryPath, bytes, { flag: "wx" })
    await rename(temporaryPath, path)
  } finally {
    await rm(temporaryPath, { force: true })
  }
}

export async function verifyNanokaSnapshot(options: {
  version: string
  cacheRoot?: string
}): Promise<SnapshotSummary> {
  const snapshotDirectory = join(
    options.cacheRoot ?? rawNanokaCacheDirectory,
    validateVersion(options.version),
  )
  const snapshotPath = join(snapshotDirectory, nanokaSnapshotFileName)
  let snapshotBytes: Uint8Array
  try {
    snapshotBytes = new Uint8Array(await readFile(snapshotPath))
  } catch (error) {
    throw new Error(
      `快照缺少 ${nanokaSnapshotFileName}：${snapshotDirectory}`,
      { cause: error },
    )
  }
  const manifest = parseSnapshotManifest(
    decodeUtf8Json(snapshotBytes, snapshotPath),
    options.version,
  )
  const expectedFiles = new Map(manifest.files.map((file) => [file.path, file]))
  const {
    files: actualFiles,
    directories,
    unsupportedEntries,
  } = await collectSnapshotDirectoryEntries(snapshotDirectory)
  const actualFileSet = new Set(actualFiles)
  const expectedDirectories = collectExpectedDirectories(manifest.files)
  const problems: string[] = []

  const missingFiles = manifest.files
    .map((file) => file.path)
    .filter((path) => !actualFileSet.has(path))
    .toSorted()
  if (missingFiles.length > 0)
    problems.push(`缺少文件：${missingFiles.join("、")}`)

  const extraFiles = actualFiles
    .filter(
      (path) => path !== nanokaSnapshotFileName && !expectedFiles.has(path),
    )
    .toSorted()
  if (extraFiles.length > 0) problems.push(`多余文件：${extraFiles.join("、")}`)

  const extraDirectories = directories
    .filter((path) => !expectedDirectories.has(path))
    .toSorted()
  if (extraDirectories.length > 0)
    problems.push(`多余目录：${extraDirectories.join("、")}`)

  if (unsupportedEntries.length > 0)
    problems.push(
      `不支持的文件类型：${unsupportedEntries.toSorted().join("、")}`,
    )

  for (const file of manifest.files) {
    if (!actualFileSet.has(file.path)) continue
    const bytes = new Uint8Array(
      await readFile(snapshotPathFor(snapshotDirectory, file.path)),
    )
    if (bytes.byteLength !== file.bytes) {
      problems.push(`文件字节数不一致：${file.path}`)
    } else if (sha256Hex(bytes) !== file.sha256) {
      problems.push(`文件摘要不一致：${file.path}`)
    }
  }

  const manifestFile = expectedFiles.get("manifest.json")
  if (manifestFile === undefined) {
    problems.push("文件列表缺少 manifest.json")
  } else if (manifestFile.sha256 !== manifest.upstreamManifestSha256) {
    problems.push("upstreamManifestSha256 与 manifest.json 摘要不一致")
  }

  if (problems.length > 0)
    throw new Error(`快照校验失败：${options.version}；${problems.join("；")}`)

  return {
    version: options.version,
    snapshotId: manifest.snapshotId,
    fileCount: manifest.files.length,
    snapshotDirectory,
  }
}

export async function sealNanokaSnapshot(options: {
  version: string
  cacheRoot?: string
  now?: () => Date
}): Promise<SnapshotSummary> {
  const version = validateVersion(options.version)
  const snapshotDirectory = join(
    options.cacheRoot ?? rawNanokaCacheDirectory,
    version,
  )
  if (!(await pathExists(snapshotDirectory))) {
    throw new Error(`快照目录不存在：${snapshotDirectory}`)
  }
  if (await pathExists(join(snapshotDirectory, nanokaSnapshotFileName))) {
    throw new Error(
      `快照已存在：${snapshotDirectory}。已封存的目录不可重复封存；如需重新生成，请使用新的版本目录。`,
    )
  }

  const manifestBytes = await readRequiredFile(
    join(snapshotDirectory, "manifest.json"),
    `快照目录缺少 manifest.json：${snapshotDirectory}`,
  )
  validateManifest(decodeUtf8Json(manifestBytes, "manifest.json"))

  const entries = new Map<string, Uint8Array>()
  entries.set("manifest.json", manifestBytes)
  for (const entity of supportedEntityNames) {
    const indexPath = `${entity}.json`
    const indexBytes = await readRequiredFile(
      snapshotPathFor(snapshotDirectory, indexPath),
      `快照目录缺少实体索引：${indexPath}`,
    )
    const entityIds = discoverEntityIds(
      decodeUtf8Json(indexBytes, `${entity} 索引`),
      entity,
      nanokaSourcePolicy.fetchLimits.maximumRecordsPerEntity,
    )
    for (const entityId of entityIds) {
      for (const language of nanokaSourcePolicy.languages) {
        const relativePath = `${language}/${entity}/${entityId}.json`
        const detailBytes = await readRequiredFile(
          snapshotPathFor(snapshotDirectory, relativePath),
          `快照目录缺少详情：${relativePath}`,
        )
        const description = `${entity} ${language}/${entityId} 详情`
        assertPlainDetailDocument(
          decodeUtf8Json(detailBytes, description),
          description,
        )
        entries.set(relativePath, detailBytes)
      }
    }
    entries.set(indexPath, indexBytes)
  }

  const {
    files: actualFiles,
    directories,
    unsupportedEntries,
  } = await collectSnapshotDirectoryEntries(snapshotDirectory)
  const expectedDirectories = collectExpectedDirectories(
    [...entries.keys()].map((path) => ({ path })),
  )
  const extraEntries = [
    ...actualFiles.filter(
      (path) => path !== nanokaSnapshotFileName && !entries.has(path),
    ),
    ...directories.filter((path) => !expectedDirectories.has(path)),
    ...unsupportedEntries,
  ].toSorted()
  if (extraEntries.length > 0)
    throw new Error(
      `快照目录包含清单之外的文件，已拒绝封存：${extraEntries.join("、")}。请手动检查并移出这些文件后重试。`,
    )

  const files: SnapshotFileEntry[] = [...entries.entries()].map(
    ([path, bytes]) => ({
      path,
      sha256: sha256Hex(bytes),
      bytes: bytes.byteLength,
    }),
  )
  const manifest = createSnapshotManifest({
    version,
    upstreamManifestSha256: sha256Hex(manifestBytes),
    languages: nanokaSourcePolicy.languages,
    entities: supportedEntityNames,
    files,
    provenance: {
      origin: "seal",
      sealedAt: (options.now?.() ?? new Date()).toISOString(),
    },
  })
  await writeSnapshotManifest(snapshotDirectory, manifest)
  return {
    version,
    snapshotId: manifest.snapshotId,
    fileCount: manifest.files.length,
    snapshotDirectory,
  }
}

function parseSnapshotManifest(
  value: unknown,
  expectedVersion: string,
): SnapshotManifest {
  if (!isPlainObject(value)) throw new Error("snapshot.json 必须是普通对象")
  if (value.format !== nanokaSnapshotFormat) {
    throw new Error(`不支持的 snapshot.json 格式：${String(value.format)}`)
  }
  if (value.sourceId !== nanokaSourcePolicy.sourceId) {
    throw new Error("snapshot.json 的 sourceId 不匹配")
  }
  if (value.version !== expectedVersion) {
    throw new Error(`snapshot.json 版本不匹配：${String(value.version)}`)
  }
  const upstreamManifestSha256 = requireSha256(
    value.upstreamManifestSha256,
    "upstreamManifestSha256",
  )
  const languages = requireLanguages(value.languages)
  const entities = requireEntities(value.entities)
  const files = requireFileEntries(value.files)
  if (!files.some((file) => file.path === "manifest.json")) {
    throw new Error("snapshot.json 文件列表缺少 manifest.json")
  }
  for (const entity of entities) {
    if (!files.some((file) => file.path === `${entity}.json`)) {
      throw new Error(`snapshot.json 文件列表缺少 ${entity} 索引`)
    }
  }
  const snapshotId = requireSha256(value.snapshotId, "snapshotId")
  if (computeSnapshotId(files) !== snapshotId) {
    throw new Error("snapshot.json 的 snapshotId 与文件列表不一致")
  }
  const provenance: SnapshotProvenance =
    value.origin === "fetch"
      ? {
          origin: "fetch",
          capturedAt: requireTimestamp(value.capturedAt, "capturedAt"),
        }
      : value.origin === "seal"
        ? {
            origin: "seal",
            sealedAt: requireTimestamp(value.sealedAt, "sealedAt"),
          }
        : (() => {
            throw new Error("snapshot.json 缺少有效的 origin")
          })()
  return {
    format: nanokaSnapshotFormat,
    sourceId: nanokaSourcePolicy.sourceId,
    version: expectedVersion,
    upstreamManifestSha256,
    ...provenance,
    languages,
    entities,
    files,
    snapshotId,
  }
}

function requireLanguages(value: unknown): string[] {
  if (
    !Array.isArray(value) ||
    value.length === 0 ||
    value.some((language) => typeof language !== "string") ||
    value.some(
      (language) =>
        !supportedLanguages.includes(
          language as (typeof supportedLanguages)[number],
        ),
    ) ||
    new Set(value).size !== value.length
  ) {
    throw new Error("snapshot.json 的 languages 无效")
  }
  return value as string[]
}

function requireEntities(value: unknown): EntityName[] {
  if (
    !Array.isArray(value) ||
    value.length === 0 ||
    value.some(
      (entity) =>
        typeof entity !== "string" ||
        !supportedEntityNames.includes(entity as EntityName),
    ) ||
    new Set(value).size !== value.length
  ) {
    throw new Error("snapshot.json 的 entities 无效")
  }
  return value as EntityName[]
}

function requireFileEntries(value: unknown): SnapshotFileEntry[] {
  if (!Array.isArray(value) || value.length === 0) {
    throw new Error("snapshot.json 的 files 必须是非空数组")
  }
  const paths = new Set<string>()
  const files = value.map((entry): SnapshotFileEntry => {
    if (!isPlainObject(entry)) {
      throw new Error("snapshot.json 的 files 条目必须是普通对象")
    }
    if (
      typeof entry.path !== "string" ||
      !isValidSnapshotRelativePath(entry.path)
    ) {
      throw new Error("snapshot.json 的 files 包含非法路径")
    }
    if (paths.has(entry.path)) {
      throw new Error(`snapshot.json 的 files 包含重复路径：${entry.path}`)
    }
    paths.add(entry.path)
    if (!Number.isSafeInteger(entry.bytes) || (entry.bytes as number) < 0) {
      throw new Error(`snapshot.json 的 files 字节数无效：${entry.path}`)
    }
    return {
      path: entry.path,
      sha256: requireSha256(entry.sha256, `files[${entry.path}].sha256`),
      bytes: entry.bytes as number,
    }
  })
  const sorted = files.toSorted(compareSnapshotPaths)
  if (files.some((file, index) => file.path !== sorted[index]?.path)) {
    throw new Error("snapshot.json 的 files 必须按路径排序")
  }
  return files
}

function requireSha256(value: unknown, field: string): string {
  if (typeof value !== "string" || !/^[0-9a-f]{64}$/u.test(value)) {
    throw new Error(`snapshot.json 的 ${field} 不是 sha256`)
  }
  return value
}

function requireTimestamp(value: unknown, field: string): string {
  if (typeof value !== "string") {
    throw new Error(`snapshot.json 的 ${field} 必须是 ISO 时间`)
  }
  const date = new Date(value)
  if (Number.isNaN(date.getTime()) || date.toISOString() !== value) {
    throw new Error(`snapshot.json 的 ${field} 必须是 ISO 时间`)
  }
  return value
}

function isValidSnapshotRelativePath(path: string): boolean {
  if (path === "" || path.includes("\\") || path.startsWith("/")) return false
  return path
    .split("/")
    .every((segment) => segment !== "" && segment !== "." && segment !== "..")
}

function compareSnapshotPaths(
  left: { path: string },
  right: { path: string },
): number {
  return left.path < right.path ? -1 : left.path > right.path ? 1 : 0
}

function snapshotPathFor(
  snapshotDirectory: string,
  relativePath: string,
): string {
  return join(snapshotDirectory, ...relativePath.split("/"))
}

function collectExpectedDirectories(
  files: readonly { path: string }[],
): Set<string> {
  const directories = new Set<string>()
  for (const file of files) {
    const segments = file.path.split("/")
    for (let index = 1; index < segments.length; index += 1) {
      directories.add(segments.slice(0, index).join("/"))
    }
  }
  return directories
}

async function collectSnapshotDirectoryEntries(
  snapshotDirectory: string,
): Promise<{
  files: string[]
  directories: string[]
  unsupportedEntries: string[]
}> {
  const files: string[] = []
  const directories: string[] = []
  const unsupportedEntries: string[] = []
  const visit = async (relativeDirectory: string): Promise<void> => {
    const entries = await readdir(
      relativeDirectory === ""
        ? snapshotDirectory
        : snapshotPathFor(snapshotDirectory, relativeDirectory),
      { withFileTypes: true },
    )
    for (const entry of entries) {
      const relativePath =
        relativeDirectory === ""
          ? entry.name
          : `${relativeDirectory}/${entry.name}`
      if (entry.isDirectory()) {
        directories.push(relativePath)
        await visit(relativePath)
      } else if (entry.isFile()) {
        files.push(relativePath)
      } else {
        unsupportedEntries.push(relativePath)
      }
    }
  }
  await visit("")
  return { files, directories, unsupportedEntries }
}

async function readRequiredFile(
  path: string,
  missingMessage: string,
): Promise<Uint8Array> {
  try {
    return new Uint8Array(await readFile(path))
  } catch (error) {
    if (isMissingPathError(error))
      throw new Error(missingMessage, { cause: error })
    throw new Error(`${missingMessage}（读取失败）`, { cause: error })
  }
}

async function pathExists(path: string): Promise<boolean> {
  try {
    await lstat(path)
    return true
  } catch (error) {
    if (isMissingPathError(error)) return false
    throw error
  }
}

function isMissingPathError(error: unknown): boolean {
  return (
    error instanceof Error &&
    "code" in error &&
    (error as NodeJS.ErrnoException).code === "ENOENT"
  )
}
