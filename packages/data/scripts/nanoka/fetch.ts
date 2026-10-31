import { randomUUID } from "node:crypto"
import { lstat, mkdir, rename, rm, writeFile } from "node:fs/promises"
import { dirname, join } from "node:path"
import type { NanokaHttpClient } from "./http.ts"
import {
  assertPlainDetailDocument,
  buildEntityDetailUrl,
  buildEntityIndexUrl,
  buildManifestUrl,
  decodeUtf8Json,
  discoverEntityIds,
  supportedEntityNames,
  type EntityName,
  type NanokaManifest,
  type SourcePolicy,
  validateManifest,
  validateVersion,
} from "./policy.ts"
import {
  createSnapshotManifest,
  rawNanokaCacheDirectory,
  sha256Hex,
  writeSnapshotManifest,
  type SnapshotFileEntry,
} from "./snapshot.ts"

export type FetchProgress =
  | {
      stage: "preparing"
      requestedEntities: EntityName[]
    }
  | {
      stage: "entity-discovered"
      entity: EntityName
      recordCount: number
      detailCount: number
    }
  | {
      stage: "entity-details"
      entity: EntityName
      completed: number
      total: number
    }

export interface NanokaFetchResult {
  entities: EntityName[]
  recordCounts: Record<EntityName, number>
  fetchedAssetCount: number
  fetchedBytes: number
  snapshotDirectory: string
  snapshotId: string
}

/** 调度窗口只限制同时挂起的任务数；真实请求并发由 HTTP 客户端的槽位决定。 */
const scheduledTaskWindow = 16

export async function fetchUpstreamManifest(
  policy: SourcePolicy,
  httpClient: NanokaHttpClient,
): Promise<{
  bytes: Uint8Array
  manifest: NanokaManifest
}> {
  const bytes = await httpClient.fetchAsset(buildManifestUrl(policy))
  return {
    bytes,
    manifest: validateManifest(decodeUtf8Json(bytes, "Nanoka manifest")),
  }
}

export async function fetchNanokaData(options: {
  policy: SourcePolicy
  httpClient: NanokaHttpClient
  upstreamManifestBytes: Uint8Array
  upstreamManifest: NanokaManifest
  version: string
  entities?: readonly string[]
  cacheRoot?: string
  now?: () => Date
  onProgress?: (progress: FetchProgress) => void
}): Promise<NanokaFetchResult> {
  const {
    policy,
    httpClient,
    upstreamManifest,
    upstreamManifestBytes,
    version,
  } = options
  validateVersion(version)
  if (!upstreamManifest.zzz.available.includes(version))
    throw new Error(`版本不在 manifest available 中：${version}`)

  const entities = normalizeSelectedEntities(options.entities)
  const cacheRoot = options.cacheRoot ?? rawNanokaCacheDirectory
  const snapshotDirectory = join(cacheRoot, version)
  const budget = createFetchBudget(policy)
  const recordCounts = Object.fromEntries(
    supportedEntityNames.map((entity) => [entity, 0]),
  ) as Record<EntityName, number>

  options.onProgress?.({ stage: "preparing", requestedEntities: entities })

  await mkdir(cacheRoot, { recursive: true })
  await assertSnapshotTargetAbsent(snapshotDirectory)
  const stagingDirectory = join(
    cacheRoot,
    `.staging-${version}-${randomUUID()}`,
  )
  await mkdir(stagingDirectory)
  const files: SnapshotFileEntry[] = []

  try {
    budget.reserveAsset(upstreamManifestBytes.byteLength)
    await writeStagedAsset(
      stagingDirectory,
      "manifest.json",
      upstreamManifestBytes,
      files,
    )

    for (const entity of entities) {
      budget.assertAssetCapacity(1)
      const indexBytes = await httpClient.fetchAsset(
        buildEntityIndexUrl(policy, version, entity),
      )
      budget.reserveAsset(indexBytes.byteLength)
      const entityIds = discoverEntityIds(
        decodeUtf8Json(indexBytes, `${entity} 索引`),
        entity,
        policy.fetchLimits.maximumRecordsPerEntity,
      )
      budget.assertAssetCapacity(entityIds.length * policy.languages.length)
      recordCounts[entity] = entityIds.length

      const detailTasks = entityIds.flatMap((entityId) =>
        policy.languages.map((language) => ({ entityId, language })),
      )
      options.onProgress?.({
        stage: "entity-discovered",
        entity,
        recordCount: entityIds.length,
        detailCount: detailTasks.length,
      })

      let completed = 0
      await runWithBoundedTaskWindow(
        detailTasks,
        async ({ entityId, language }) => {
          const description = `${entity} ${language}/${entityId} 详情`
          const bytes = await httpClient.fetchAsset(
            buildEntityDetailUrl(policy, version, language, entity, entityId),
          )
          budget.reserveAsset(bytes.byteLength)
          assertPlainDetailDocument(
            decodeUtf8Json(bytes, description),
            description,
          )
          await writeStagedAsset(
            stagingDirectory,
            `${language}/${entity}/${entityId}.json`,
            bytes,
            files,
          )
          completed += 1
          options.onProgress?.({
            stage: "entity-details",
            entity,
            completed,
            total: detailTasks.length,
          })
        },
      )

      await writeStagedAsset(
        stagingDirectory,
        `${entity}.json`,
        indexBytes,
        files,
      )
    }

    const snapshotManifest = createSnapshotManifest({
      version,
      upstreamManifestSha256: sha256Hex(upstreamManifestBytes),
      languages: policy.languages,
      entities,
      files,
      provenance: {
        origin: "fetch",
        capturedAt: (options.now?.() ?? new Date()).toISOString(),
      },
    })
    await writeSnapshotManifest(stagingDirectory, snapshotManifest)
    await assertSnapshotTargetAbsent(snapshotDirectory)
    try {
      await rename(stagingDirectory, snapshotDirectory)
    } catch (error) {
      throw new Error(
        `快照写入失败：无法把暂存目录重命名为 ${snapshotDirectory}`,
        { cause: error },
      )
    }

    return {
      entities,
      recordCounts,
      fetchedAssetCount: budget.assetCount(),
      fetchedBytes: budget.totalBytes(),
      snapshotDirectory,
      snapshotId: snapshotManifest.snapshotId,
    }
  } catch (error) {
    await rm(stagingDirectory, { recursive: true, force: true })
    throw error
  }
}

async function writeStagedAsset(
  stagingDirectory: string,
  relativePath: string,
  bytes: Uint8Array,
  files: SnapshotFileEntry[],
): Promise<void> {
  const path = join(stagingDirectory, ...relativePath.split("/"))
  await mkdir(dirname(path), { recursive: true })
  await writeFile(path, bytes)
  files.push({
    path: relativePath,
    sha256: sha256Hex(bytes),
    bytes: bytes.byteLength,
  })
}

async function assertSnapshotTargetAbsent(path: string): Promise<void> {
  if (!(await pathExists(path))) return
  throw new Error(
    `目标快照目录已存在：${path}。快照不可变，不会覆盖已有目录；请移走或删除该目录，或选择其他版本。`,
  )
}

async function pathExists(path: string): Promise<boolean> {
  try {
    await lstat(path)
    return true
  } catch (error) {
    if (
      error instanceof Error &&
      "code" in error &&
      (error as NodeJS.ErrnoException).code === "ENOENT"
    )
      return false
    throw error
  }
}

function normalizeSelectedEntities(names?: readonly string[]): EntityName[] {
  if (names === undefined || names.length === 0)
    return [...supportedEntityNames]
  const requested = new Set<EntityName>()
  for (const name of names) {
    if (!isEntityName(name))
      throw new Error(`未知或未实现的 Nanoka 实体：${name}`)
    requested.add(name)
  }
  return supportedEntityNames.filter((name) => requested.has(name))
}

function isEntityName(value: string): value is EntityName {
  return supportedEntityNames.includes(value as EntityName)
}

function createFetchBudget(policy: SourcePolicy): {
  reserveAsset(bytes: number): void
  assertAssetCapacity(count: number): void
  assetCount(): number
  totalBytes(): number
} {
  let assetCount = 0
  let totalBytes = 0
  const assertAssetCapacity = (count: number): void => {
    if (
      !Number.isSafeInteger(count) ||
      count < 0 ||
      count > policy.fetchLimits.maximumAssetsPerRun - assetCount
    )
      throw new Error(
        `本次抓取资源数量超过上限 ${policy.fetchLimits.maximumAssetsPerRun}`,
      )
  }
  return {
    reserveAsset(bytes) {
      assertAssetCapacity(1)
      if (bytes > policy.fetchLimits.maximumBytesPerRun - totalBytes)
        throw new Error(
          `本次抓取总字节数超过上限 ${policy.fetchLimits.maximumBytesPerRun}`,
        )
      assetCount += 1
      totalBytes += bytes
    },
    assertAssetCapacity,
    assetCount: () => assetCount,
    totalBytes: () => totalBytes,
  }
}

async function runWithBoundedTaskWindow<T>(
  values: readonly T[],
  operation: (value: T) => Promise<void>,
): Promise<void> {
  let nextIndex = 0
  let failure: unknown
  const worker = async (): Promise<void> => {
    while (failure === undefined) {
      const index = nextIndex
      nextIndex += 1
      if (index >= values.length) return
      try {
        await operation(values[index] as T)
      } catch (error) {
        failure = error
      }
    }
  }
  await Promise.all(
    Array.from(
      { length: Math.min(scheduledTaskWindow, values.length) },
      async () => worker(),
    ),
  )
  if (failure !== undefined) throw failure
}
