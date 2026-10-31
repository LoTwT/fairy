import {
  mkdir,
  mkdtemp,
  readFile,
  readdir,
  rm,
  stat,
  writeFile,
} from "node:fs/promises"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { afterEach, describe, expect, it, vi } from "vitest"
import {
  fetchNanokaData,
  fetchUpstreamManifest,
} from "../scripts/nanoka/fetch.ts"
import { NanokaHttpClient } from "../scripts/nanoka/http.ts"
import type { NanokaManifest, SourcePolicy } from "../scripts/nanoka/policy.ts"
import {
  computeSnapshotId,
  sha256Hex,
  verifyNanokaSnapshot,
} from "../scripts/nanoka/snapshot.ts"
import { nanokaSourcePolicy } from "../scripts/nanoka/source.ts"

const temporaryDirectories: string[] = []
const manifest: NanokaManifest = {
  zzz: {
    live: "3.0",
    latest: "3.0",
    available: ["3.0"],
  },
}
const manifestBytes = bytes(JSON.stringify(manifest))
const fixedDate = new Date("2026-10-31T08:00:00.000Z")

afterEach(async () => {
  await Promise.all(
    temporaryDirectories
      .splice(0)
      .map((directory) => rm(directory, { force: true, recursive: true })),
  )
})

describe("Nanoka snapshot fetch", () => {
  it("writes a complete snapshot with a verifiable manifest", async () => {
    const policy = testPolicy()
    const cacheRoot = await temporaryDirectory()
    const indexBytes = bytes('{"20":{"name":"Billy"},"3":{"name":"Anby"}}\n')
    const detailBytes = new Map([
      ["zh/3", bytes('{"id":3,"name":"安比"}\n')],
      ["en/3", bytes('{"id":3,"name":"Anby"}\n')],
      ["zh/20", bytes('{"id":20,"name":"比利"}\n')],
      ["en/20", bytes('{"id":20,"name":"Billy"}\n')],
    ])
    const fetchImplementation = vi.fn<typeof fetch>(async (input) => {
      const url = new URL(String(input))
      if (url.pathname.endsWith("/character.json"))
        return jsonResponse(indexBytes)
      const match = /\/(zh|en)\/character\/(\d+)\.json$/u.exec(url.pathname)
      if (match !== null) {
        const body = detailBytes.get(`${match[1]}/${match[2]}`)
        if (body !== undefined) return jsonResponse(body)
      }
      return new Response("missing", { status: 404 })
    })
    const progress: string[] = []
    const result = await fetchNanokaData({
      policy,
      httpClient: new NanokaHttpClient(policy, {
        fetchImplementation,
        sleep: async () => {},
      }),
      upstreamManifestBytes: manifestBytes,
      upstreamManifest: manifest,
      version: "3.0",
      entities: ["character"],
      cacheRoot,
      now: () => fixedDate,
      onProgress(event) {
        progress.push(event.stage)
      },
    })

    expect(result).toMatchObject({
      entities: ["character"],
      fetchedAssetCount: 6,
      recordCounts: { character: 2 },
      snapshotDirectory: join(cacheRoot, "3.0"),
    })
    expect(result.snapshotId).toMatch(/^[0-9a-f]{64}$/u)
    expect(await readdir(cacheRoot)).toEqual(["3.0"])

    const snapshot = JSON.parse(
      await readFile(join(cacheRoot, "3.0", "snapshot.json"), "utf8"),
    ) as Record<string, unknown> & {
      files: Array<{ path: string; sha256: string; bytes: number }>
      snapshotId: string
    }
    expect(snapshot).toMatchObject({
      format: "fairy-nanoka-snapshot/v1",
      sourceId: "nanoka-zzz",
      version: "3.0",
      origin: "fetch",
      capturedAt: fixedDate.toISOString(),
      upstreamManifestSha256: sha256Hex(manifestBytes),
      languages: ["zh", "en"],
      entities: ["character"],
    })
    expect(snapshot).not.toHaveProperty("sealedAt")
    expect(snapshot.files.map((file) => file.path)).toEqual([
      "character.json",
      "en/character/20.json",
      "en/character/3.json",
      "manifest.json",
      "zh/character/20.json",
      "zh/character/3.json",
    ])
    const expectedBytes = new Map<string, Uint8Array>([
      ["character.json", indexBytes],
      ["manifest.json", manifestBytes],
      ...[...detailBytes.entries()].map(
        ([key, body]) =>
          [
            key.replace(/^(zh|en)\//u, "$1/character/") + ".json",
            body,
          ] as const,
      ),
    ])
    for (const file of snapshot.files) {
      const body = expectedBytes.get(file.path)
      expect(body).toBeDefined()
      expect(file.sha256).toBe(sha256Hex(body!))
      expect(file.bytes).toBe(body!.byteLength)
    }
    expect(snapshot.snapshotId).toBe(computeSnapshotId(snapshot.files))
    expect(snapshot.snapshotId).toBe(result.snapshotId)
    expect(progress).toContain("preparing")
    expect(progress.filter((stage) => stage === "entity-details")).toHaveLength(
      4,
    )

    await expect(
      verifyNanokaSnapshot({ version: "3.0", cacheRoot }),
    ).resolves.toMatchObject({
      snapshotId: result.snapshotId,
      fileCount: snapshot.files.length,
    })
  })

  it.each([false, true])(
    "refuses to overwrite an existing version directory (snapshot present: %s)",
    async (withSnapshot) => {
      const policy = testPolicy()
      const cacheRoot = await temporaryDirectory()
      const target = join(cacheRoot, "3.0")
      await mkdir(target)
      await writeFile(join(target, "manifest.json"), '{"legacy":true}\n')
      if (withSnapshot) await writeFile(join(target, "snapshot.json"), "{}\n")
      const fetchImplementation = vi.fn<typeof fetch>(async () =>
        jsonResponse(bytes("{}")),
      )

      await expect(
        fetchNanokaData({
          policy,
          httpClient: new NanokaHttpClient(policy, {
            fetchImplementation,
            sleep: async () => {},
          }),
          upstreamManifestBytes: manifestBytes,
          upstreamManifest: manifest,
          version: "3.0",
          entities: ["character"],
          cacheRoot,
        }),
      ).rejects.toThrow("目标快照目录已存在")
      expect(fetchImplementation).not.toHaveBeenCalled()
      expect(await readFile(join(target, "manifest.json"), "utf8")).toBe(
        '{"legacy":true}\n',
      )
      expect((await readdir(cacheRoot)).toSorted()).toEqual(["3.0"])
    },
  )

  it("removes the staging directory and leaves no partial snapshot on failure", async () => {
    const policy = testPolicy()
    const cacheRoot = await temporaryDirectory()
    const fetchImplementation = vi.fn<typeof fetch>(async (input) => {
      const path = new URL(String(input)).pathname
      if (path.endsWith("/character.json"))
        return jsonResponse(bytes('{"3":{"name":"Anby"}}'))
      if (path.includes("/zh/")) return jsonResponse(bytes("{"))
      return jsonResponse(bytes('{"id":3}'))
    })

    await expect(
      fetchNanokaData({
        policy,
        httpClient: new NanokaHttpClient(policy, {
          fetchImplementation,
          sleep: async () => {},
        }),
        upstreamManifestBytes: manifestBytes,
        upstreamManifest: manifest,
        version: "3.0",
        entities: ["character"],
        cacheRoot,
      }),
    ).rejects.toThrow("不是有效 JSON")
    expect(await readdir(cacheRoot)).toEqual([])
    await expect(stat(join(cacheRoot, "3.0"))).rejects.toMatchObject({
      code: "ENOENT",
    })
  })

  it("records only the selected entities in a subset snapshot", async () => {
    const policy = testPolicy()
    const cacheRoot = await temporaryDirectory()
    const client = new NanokaHttpClient(policy, {
      fetchImplementation: async (input) => {
        const path = new URL(String(input)).pathname
        if (path.endsWith("/equipment.json"))
          return jsonResponse(bytes('{"3":{"name":"Woodpecker"}}'))
        return jsonResponse(bytes('{"id":3}'))
      },
      sleep: async () => {},
    })
    const result = await fetchNanokaData({
      policy,
      httpClient: client,
      upstreamManifestBytes: manifestBytes,
      upstreamManifest: manifest,
      version: "3.0",
      entities: ["equipment"],
      cacheRoot,
      now: () => fixedDate,
    })
    const snapshot = JSON.parse(
      await readFile(join(cacheRoot, "3.0", "snapshot.json"), "utf8"),
    ) as { entities: string[]; files: Array<{ path: string }> }

    expect(result.entities).toEqual(["equipment"])
    expect(snapshot.entities).toEqual(["equipment"])
    expect(snapshot.files.map((file) => file.path)).toEqual([
      "en/equipment/3.json",
      "equipment.json",
      "manifest.json",
      "zh/equipment/3.json",
    ])
  })

  it("rejects an unavailable version before making requests or writing files", async () => {
    const policy = testPolicy()
    const cacheRoot = await temporaryDirectory()
    const fetchImplementation = vi.fn<typeof fetch>(async () =>
      jsonResponse(bytes('{"1":{}}')),
    )
    await expect(
      fetchNanokaData({
        policy,
        httpClient: new NanokaHttpClient(policy, {
          fetchImplementation,
          sleep: async () => {},
        }),
        upstreamManifestBytes: manifestBytes,
        upstreamManifest: manifest,
        version: "4.0",
        entities: ["character"],
        cacheRoot,
      }),
    ).rejects.toThrow("不在 manifest available")
    expect(fetchImplementation).not.toHaveBeenCalled()
    expect(await readdir(cacheRoot)).toEqual([])
  })

  it("deduplicates entity selections and processes them in registry order", async () => {
    const policy = testPolicy()
    const cacheRoot = await temporaryDirectory()
    const requestedIndexes: string[] = []
    const client = new NanokaHttpClient(policy, {
      fetchImplementation: async (input) => {
        const path = new URL(String(input)).pathname
        if (/\/zzz\/3\.0\/(character|equipment)\.json$/u.test(path)) {
          requestedIndexes.push(path)
          return jsonResponse(bytes('{"1":{}}'))
        }
        return jsonResponse(bytes("{}"))
      },
      sleep: async () => {},
    })
    const result = await fetchNanokaData({
      policy,
      httpClient: client,
      upstreamManifestBytes: manifestBytes,
      upstreamManifest: manifest,
      version: "3.0",
      entities: ["equipment", "character", "character"],
      cacheRoot,
    })
    expect(result.entities).toEqual(["character", "equipment"])
    expect(result.fetchedAssetCount).toBe(7)
    expect(requestedIndexes).toEqual([
      "/zzz/3.0/character.json",
      "/zzz/3.0/equipment.json",
    ])
  })

  it("fetches and validates the upstream version manifest", async () => {
    const policy = testPolicy()
    const manifestBody = bytes(
      '{"zzz":{"live":"3.0","latest":"3.0","available":["3.0"]}}\n',
    )
    const client = new NanokaHttpClient(policy, {
      fetchImplementation: async () => jsonResponse(manifestBody),
      sleep: async () => {},
    })

    const result = await fetchUpstreamManifest(policy, client)

    expect(result.manifest).toEqual(manifest)
    expect(result.bytes).toEqual(manifestBody)
  })

  it.each([
    ["{}", "索引不能为空"],
    ['{"01":{}}', "非法实体 ID"],
    ['{"1":null}', "必须是普通对象"],
    ['{"1":[]}', "必须是普通对象"],
  ])(
    "rejects invalid index %s before requesting details or publishing it",
    async (indexJson, message) => {
      const policy = testPolicy()
      const cacheRoot = await temporaryDirectory()
      const fetchImplementation = vi.fn<typeof fetch>(async () =>
        jsonResponse(bytes(indexJson)),
      )
      await expect(
        fetchNanokaData({
          policy,
          httpClient: new NanokaHttpClient(policy, {
            fetchImplementation,
            sleep: async () => {},
          }),
          upstreamManifestBytes: manifestBytes,
          upstreamManifest: manifest,
          version: "3.0",
          entities: ["character"],
          cacheRoot,
        }),
      ).rejects.toThrow(message)
      expect(fetchImplementation).toHaveBeenCalledTimes(1)
      expect(await readdir(cacheRoot)).toEqual([])
    },
  )

  it("bounds discovered records and rejects unsupported entities", async () => {
    const basePolicy = testPolicy()
    const policy: SourcePolicy = {
      ...basePolicy,
      fetchLimits: {
        ...basePolicy.fetchLimits,
        maximumRecordsPerEntity: 1,
      },
    }
    const cacheRoot = await temporaryDirectory()
    const fetchImplementation = vi.fn<typeof fetch>(async () =>
      jsonResponse(bytes('{"1":{},"2":{}}')),
    )

    await expect(
      fetchNanokaData({
        policy,
        httpClient: new NanokaHttpClient(policy, {
          fetchImplementation,
          sleep: async () => {},
        }),
        upstreamManifestBytes: manifestBytes,
        upstreamManifest: manifest,
        version: "3.0",
        entities: ["character"],
        cacheRoot,
      }),
    ).rejects.toThrow("记录数 2 超过单实体上限 1")
    expect(fetchImplementation).toHaveBeenCalledTimes(1)
    expect(await readdir(cacheRoot)).toEqual([])

    await expect(
      fetchNanokaData({
        policy,
        httpClient: new NanokaHttpClient(policy, {
          fetchImplementation,
          sleep: async () => {},
        }),
        upstreamManifestBytes: manifestBytes,
        upstreamManifest: manifest,
        version: "3.0",
        entities: ["unknown"],
        cacheRoot,
      }),
    ).rejects.toThrow("未知或未实现")
    expect(await readdir(cacheRoot)).toEqual([])
  })

  it.each([1, 4])(
    "does not request another index after using all %s asset slots",
    async (maximumAssetsPerRun) => {
      const policy = testPolicy()
      policy.fetchLimits.maximumAssetsPerRun = maximumAssetsPerRun
      const cacheRoot = await temporaryDirectory()
      const fetchImplementation = vi.fn<typeof fetch>(async (input) =>
        jsonResponse(
          bytes(
            new URL(String(input)).pathname.endsWith("/character.json")
              ? '{"1":{}}'
              : "{}",
          ),
        ),
      )
      await expect(
        fetchNanokaData({
          policy,
          httpClient: new NanokaHttpClient(policy, {
            fetchImplementation,
            sleep: async () => {},
          }),
          upstreamManifestBytes: manifestBytes,
          upstreamManifest: manifest,
          version: "3.0",
          entities: ["character", "equipment"],
          cacheRoot,
        }),
      ).rejects.toThrow(`本次抓取资源数量超过上限 ${maximumAssetsPerRun}`)
      expect(fetchImplementation).toHaveBeenCalledTimes(maximumAssetsPerRun - 1)
      expect(await readdir(cacheRoot)).toEqual([])
    },
  )

  it("rejects runs whose discovered assets exceed the configured budget", async () => {
    const basePolicy = testPolicy()
    const policy: SourcePolicy = {
      ...basePolicy,
      fetchLimits: {
        ...basePolicy.fetchLimits,
        maximumAssetsPerRun: 3,
      },
    }
    const cacheRoot = await temporaryDirectory()
    const fetchImplementation = vi.fn<typeof fetch>(async () =>
      jsonResponse(bytes('{"3":{"name":"Anby"}}')),
    )

    await expect(
      fetchNanokaData({
        policy,
        httpClient: new NanokaHttpClient(policy, {
          fetchImplementation,
          sleep: async () => {},
        }),
        upstreamManifestBytes: manifestBytes,
        upstreamManifest: manifest,
        version: "3.0",
        entities: ["character"],
        cacheRoot,
      }),
    ).rejects.toThrow("本次抓取资源数量超过上限 3")
    expect(fetchImplementation).toHaveBeenCalledTimes(1)
    expect(await readdir(cacheRoot)).toEqual([])
  })

  it("rejects runs whose cumulative bytes exceed the configured budget", async () => {
    const indexBytes = bytes('{"3":{"name":"Anby"}}')
    const detailBytes = bytes('{"id":3}')
    const basePolicy = testPolicy()
    const policy: SourcePolicy = {
      ...basePolicy,
      requestPolicy: {
        ...basePolicy.requestPolicy,
        maxConcurrency: 1,
      },
      fetchLimits: {
        ...basePolicy.fetchLimits,
        maximumBytesPerRun: manifestBytes.byteLength + indexBytes.byteLength,
      },
    }
    const cacheRoot = await temporaryDirectory()
    const fetchImplementation = vi.fn<typeof fetch>(async (input) =>
      new URL(String(input)).pathname.endsWith("/character.json")
        ? jsonResponse(indexBytes)
        : jsonResponse(detailBytes),
    )

    await expect(
      fetchNanokaData({
        policy,
        httpClient: new NanokaHttpClient(policy, {
          fetchImplementation,
          sleep: async () => {},
        }),
        upstreamManifestBytes: manifestBytes,
        upstreamManifest: manifest,
        version: "3.0",
        entities: ["character"],
        cacheRoot,
      }),
    ).rejects.toThrow("本次抓取总字节数超过上限")
    // 调度窗口会同时挂起两份详情请求；HTTP 槽位限制只约束在途请求。
    expect(fetchImplementation.mock.calls.length).toBeGreaterThanOrEqual(2)
    expect(await readdir(cacheRoot)).toEqual([])
  })

  it("rejects non-object indexes and detail documents", async () => {
    const policy = testPolicy()
    const cacheRoot = await temporaryDirectory()
    const indexClient = new NanokaHttpClient(policy, {
      fetchImplementation: async () => jsonResponse(bytes("[]")),
      sleep: async () => {},
    })
    await expect(
      fetchNanokaData({
        policy,
        httpClient: indexClient,
        upstreamManifestBytes: manifestBytes,
        upstreamManifest: manifest,
        version: "3.0",
        entities: ["character"],
        cacheRoot,
      }),
    ).rejects.toThrow("索引必须是普通对象")

    const detailClient = new NanokaHttpClient(policy, {
      fetchImplementation: async (input) =>
        new URL(String(input)).pathname.endsWith("/character.json")
          ? jsonResponse(bytes('{"3":{}}'))
          : jsonResponse(bytes("[]")),
      sleep: async () => {},
    })
    await expect(
      fetchNanokaData({
        policy,
        httpClient: detailClient,
        upstreamManifestBytes: manifestBytes,
        upstreamManifest: manifest,
        version: "3.0",
        entities: ["character"],
        cacheRoot,
      }),
    ).rejects.toThrow("详情必须是普通对象")
    expect(await readdir(cacheRoot)).toEqual([])
  })

  it("rejects impractically long entity IDs before creating detail tasks", async () => {
    const policy = testPolicy()
    const cacheRoot = await temporaryDirectory()
    const fetchImplementation = vi.fn<typeof fetch>(async () =>
      jsonResponse(bytes(`{"${"1".repeat(33)}":{}}`)),
    )

    await expect(
      fetchNanokaData({
        policy,
        httpClient: new NanokaHttpClient(policy, {
          fetchImplementation,
          sleep: async () => {},
        }),
        upstreamManifestBytes: manifestBytes,
        upstreamManifest: manifest,
        version: "3.0",
        entities: ["character"],
        cacheRoot,
      }),
    ).rejects.toThrow("非法实体 ID")
    expect(fetchImplementation).toHaveBeenCalledTimes(1)
    expect(await readdir(cacheRoot)).toEqual([])
  })
})

function testPolicy(): SourcePolicy {
  const policy = structuredClone(nanokaSourcePolicy)
  policy.requestPolicy.minimumStartIntervalMs = 0
  policy.requestPolicy.timeoutMs = 100
  return policy
}

async function temporaryDirectory(): Promise<string> {
  const directory = await mkdtemp(join(tmpdir(), "nanoka-fetch-"))
  temporaryDirectories.push(directory)
  return directory
}

function bytes(value: string): Uint8Array {
  return new TextEncoder().encode(value)
}

function jsonResponse(value: Uint8Array): Response {
  return new Response(value, {
    status: 200,
    headers: { "Content-Type": "application/json" },
  })
}
