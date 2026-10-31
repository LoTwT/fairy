import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises"
import { tmpdir } from "node:os"
import { dirname, join } from "node:path"
import { afterEach, describe, expect, it } from "vitest"
import { supportedEntityNames } from "../scripts/nanoka/policy.ts"
import {
  computeSnapshotId,
  sealNanokaSnapshot,
  sha256Hex,
  verifyNanokaSnapshot,
  type SnapshotManifest,
} from "../scripts/nanoka/snapshot.ts"

const temporaryDirectories: string[] = []
const manifestBytes = bytes(
  JSON.stringify({ zzz: { live: "3.0", latest: "3.0", available: ["3.0"] } }),
)
const sealedAt = new Date("2026-10-31T09:00:00.000Z")

afterEach(async () => {
  await Promise.all(
    temporaryDirectories
      .splice(0)
      .map((directory) => rm(directory, { force: true, recursive: true })),
  )
})

describe("Nanoka snapshot sealing", () => {
  it("seals a complete legacy cache with a verifiable manifest", async () => {
    const cacheRoot = await temporaryDirectory()
    await writeLegacySnapshotDirectory(join(cacheRoot, "3.0"))

    const result = await sealNanokaSnapshot({
      version: "3.0",
      cacheRoot,
      now: () => sealedAt,
    })
    const snapshot = await readSnapshot(join(cacheRoot, "3.0"))

    expect(result).toMatchObject({
      version: "3.0",
      fileCount: 1 + supportedEntityNames.length * 3,
      snapshotDirectory: join(cacheRoot, "3.0"),
    })
    expect(snapshot).toMatchObject({
      format: "fairy-nanoka-snapshot/v1",
      sourceId: "nanoka-zzz",
      version: "3.0",
      origin: "seal",
      sealedAt: sealedAt.toISOString(),
      upstreamManifestSha256: sha256Hex(manifestBytes),
      languages: ["zh", "en"],
      entities: [...supportedEntityNames],
      snapshotId: result.snapshotId,
    })
    expect(snapshot).not.toHaveProperty("capturedAt")
    expect(snapshot.files.map((file) => file.path)).toEqual(
      [
        "manifest.json",
        ...supportedEntityNames.flatMap((entity) => [
          `${entity}.json`,
          `en/${entity}/1.json`,
          `zh/${entity}/1.json`,
        ]),
      ].toSorted(),
    )
    expect(snapshot.snapshotId).toBe(computeSnapshotId(snapshot.files))

    await expect(
      verifyNanokaSnapshot({ version: "3.0", cacheRoot }),
    ).resolves.toMatchObject({
      snapshotId: result.snapshotId,
      fileCount: snapshot.files.length,
    })
  })

  it("refuses to seal a directory that already has a snapshot", async () => {
    const cacheRoot = await temporaryDirectory()
    const snapshotDirectory = join(cacheRoot, "3.0")
    await writeLegacySnapshotDirectory(snapshotDirectory)
    await writeFile(join(snapshotDirectory, "snapshot.json"), "{}\n")

    await expect(
      sealNanokaSnapshot({ version: "3.0", cacheRoot }),
    ).rejects.toThrow("快照已存在")
    expect(
      await readFile(join(snapshotDirectory, "snapshot.json"), "utf8"),
    ).toBe("{}\n")
  })

  it("rejects a missing detail without writing a snapshot", async () => {
    const cacheRoot = await temporaryDirectory()
    const snapshotDirectory = join(cacheRoot, "3.0")
    await writeLegacySnapshotDirectory(snapshotDirectory, {
      omitDetail: { entity: "character", language: "en", entityId: "1" },
    })

    await expect(
      sealNanokaSnapshot({ version: "3.0", cacheRoot }),
    ).rejects.toThrow("缺少详情：en/character/1.json")
    await expect(
      readFile(join(snapshotDirectory, "snapshot.json")),
    ).rejects.toMatchObject({ code: "ENOENT" })
  })

  it("lists files outside the index without deleting them", async () => {
    const cacheRoot = await temporaryDirectory()
    const snapshotDirectory = join(cacheRoot, "3.0")
    await writeLegacySnapshotDirectory(snapshotDirectory)
    await writeFile(
      join(snapshotDirectory, "zh", "character", "9.json.tmp-123"),
      "{}\n",
    )
    await mkdir(join(snapshotDirectory, "old-run"))

    await expect(
      sealNanokaSnapshot({ version: "3.0", cacheRoot }),
    ).rejects.toThrow(
      /快照目录包含清单之外的文件.*(old-run|zh\/character\/9\.json\.tmp-123)/u,
    )
    expect(
      await readFile(
        join(snapshotDirectory, "zh", "character", "9.json.tmp-123"),
        "utf8",
      ),
    ).toBe("{}\n")
    await expect(
      readFile(join(snapshotDirectory, "snapshot.json")),
    ).rejects.toMatchObject({ code: "ENOENT" })
  })

  it("rejects a directory without manifest.json", async () => {
    const cacheRoot = await temporaryDirectory()
    const snapshotDirectory = join(cacheRoot, "3.0")
    await mkdir(snapshotDirectory)

    await expect(
      sealNanokaSnapshot({ version: "3.0", cacheRoot }),
    ).rejects.toThrow("缺少 manifest.json")
  })

  it("rejects invalid index and detail documents", async () => {
    const cacheRoot = await temporaryDirectory()
    const snapshotDirectory = join(cacheRoot, "3.0")
    await writeLegacySnapshotDirectory(snapshotDirectory, {
      indexBytes: bytes("[]"),
    })
    await expect(
      sealNanokaSnapshot({ version: "3.0", cacheRoot }),
    ).rejects.toThrow("索引必须是普通对象")

    const otherRoot = await temporaryDirectory()
    const otherDirectory = join(otherRoot, "3.0")
    await writeLegacySnapshotDirectory(otherDirectory)
    await writeFile(join(otherDirectory, "zh", "character", "1.json"), "[]\n")
    await expect(
      sealNanokaSnapshot({ version: "3.0", cacheRoot: otherRoot }),
    ).rejects.toThrow("详情必须是普通对象")
  })
})

describe("Nanoka snapshot verification", () => {
  it("reports a tampered file", async () => {
    const cacheRoot = await temporaryDirectory()
    const snapshotDirectory = join(cacheRoot, "3.0")
    await writeLegacySnapshotDirectory(snapshotDirectory)
    await sealNanokaSnapshot({ version: "3.0", cacheRoot })
    await writeFile(
      join(snapshotDirectory, "zh", "character", "1.json"),
      '{"id":2}\n',
    )

    await expect(
      verifyNanokaSnapshot({ version: "3.0", cacheRoot }),
    ).rejects.toThrow("文件摘要不一致：zh/character/1.json")
  })

  it("reports missing and extra files", async () => {
    const cacheRoot = await temporaryDirectory()
    const snapshotDirectory = join(cacheRoot, "3.0")
    await writeLegacySnapshotDirectory(snapshotDirectory)
    await sealNanokaSnapshot({ version: "3.0", cacheRoot })
    await rm(join(snapshotDirectory, "character.json"))
    await writeFile(join(snapshotDirectory, "extra.json"), "{}\n")

    await expect(
      verifyNanokaSnapshot({ version: "3.0", cacheRoot }),
    ).rejects.toThrow(/缺少文件：character\.json.*多余文件：extra\.json/u)
  })

  it("reports a missing snapshot manifest", async () => {
    const cacheRoot = await temporaryDirectory()
    await mkdir(join(cacheRoot, "3.0"))

    await expect(
      verifyNanokaSnapshot({ version: "3.0", cacheRoot }),
    ).rejects.toThrow("快照缺少 snapshot.json")
  })

  it("rejects a manifest whose snapshotId does not match its file list", async () => {
    const cacheRoot = await temporaryDirectory()
    const snapshotDirectory = join(cacheRoot, "3.0")
    await writeLegacySnapshotDirectory(snapshotDirectory)
    await sealNanokaSnapshot({ version: "3.0", cacheRoot })
    const snapshot = await readSnapshot(snapshotDirectory)
    await writeFile(
      join(snapshotDirectory, "snapshot.json"),
      `${JSON.stringify({ ...snapshot, snapshotId: "0".repeat(64) }, null, 2)}\n`,
    )

    await expect(
      verifyNanokaSnapshot({ version: "3.0", cacheRoot }),
    ).rejects.toThrow("snapshotId 与文件列表不一致")
  })
})

describe("Nanoka snapshotId", () => {
  it("is computed from the path-sorted canonical file list", () => {
    const files = [
      { path: "zh/character/1.json", sha256: "b".repeat(64), bytes: 2 },
      { path: "manifest.json", sha256: "a".repeat(64), bytes: 10 },
    ]
    const canonical = `${"a".repeat(64)} 10 manifest.json\n${"b".repeat(64)} 2 zh/character/1.json\n`

    expect(computeSnapshotId(files)).toBe(sha256Hex(bytes(canonical)))
    expect(computeSnapshotId(files.toReversed())).toBe(computeSnapshotId(files))
    expect(
      computeSnapshotId([files[0]!, { ...files[1]!, sha256: "c".repeat(64) }]),
    ).not.toBe(computeSnapshotId(files))
  })
})

async function writeLegacySnapshotDirectory(
  directory: string,
  options: {
    indexBytes?: Uint8Array
    omitDetail?: {
      entity: string
      language: string
      entityId: string
    }
  } = {},
): Promise<void> {
  await mkdir(directory, { recursive: true })
  await writeFile(join(directory, "manifest.json"), manifestBytes)
  for (const entity of supportedEntityNames) {
    await writeSnapshotFile(
      join(directory, `${entity}.json`),
      options.indexBytes ?? bytes('{"1":{"name":"Fixture"}}\n'),
    )
    for (const language of ["zh", "en"]) {
      if (
        options.omitDetail?.entity === entity &&
        options.omitDetail.language === language &&
        options.omitDetail.entityId === "1"
      )
        continue
      await writeSnapshotFile(
        join(directory, language, entity, "1.json"),
        bytes('{"id":1}\n'),
      )
    }
  }
}

async function writeSnapshotFile(
  path: string,
  body: Uint8Array,
): Promise<void> {
  await mkdir(dirname(path), { recursive: true })
  await writeFile(path, body)
}

async function readSnapshot(directory: string): Promise<SnapshotManifest> {
  return JSON.parse(
    await readFile(join(directory, "snapshot.json"), "utf8"),
  ) as SnapshotManifest
}

async function temporaryDirectory(): Promise<string> {
  const directory = await mkdtemp(join(tmpdir(), "nanoka-snapshot-"))
  temporaryDirectories.push(directory)
  return directory
}

function bytes(value: string): Uint8Array {
  return new TextEncoder().encode(value)
}
