#!/usr/bin/env node
import { createCommandFailureHandler } from "./terminal.ts"
import { createInterface } from "node:readline/promises"
import { pathToFileURL } from "node:url"
import { NanokaHttpClient } from "./nanoka/http.ts"
import {
  selectVersion,
  type NanokaManifest,
  type VersionSelection,
} from "./nanoka/policy.ts"
import {
  sealNanokaSnapshot,
  verifyNanokaSnapshot,
  type SnapshotSummary,
} from "./nanoka/snapshot.ts"
import { nanokaSourcePolicy } from "./nanoka/source.ts"
import {
  fetchNanokaData,
  fetchUpstreamManifest,
  type FetchProgress,
} from "./nanoka/fetch.ts"

interface FetchArguments {
  command: "fetch"
  channel?: "live" | "latest"
  version?: string
  entities: string[]
}

interface VerifyArguments {
  command: "verify"
  version: string
}

interface SealArguments {
  command: "seal"
  version: string
}

export type ParsedArguments = FetchArguments | VerifyArguments | SealArguments

export function parseArguments(arguments_: string[]): ParsedArguments {
  const command = arguments_.shift()
  if (command === "verify" || command === "seal") {
    return parseSnapshotArguments(command, arguments_)
  }
  if (command !== "fetch") throw new Error("命令必须是 fetch、verify 或 seal")
  return parseFetchArguments(arguments_)
}

function parseSnapshotArguments(
  command: "verify" | "seal",
  arguments_: string[],
): VerifyArguments | SealArguments {
  const version = arguments_.shift()
  if (version === undefined || version.startsWith("--")) {
    throw new Error(`${command} 需要版本号`)
  }
  if (arguments_.length > 0) throw new Error(`未知参数：${arguments_[0]}`)
  return command === "verify"
    ? { command: "verify", version }
    : { command: "seal", version }
}

function parseFetchArguments(arguments_: string[]): FetchArguments {
  let channel: "live" | "latest" | undefined
  let version: string | undefined
  const entities: string[] = []
  while (arguments_.length > 0) {
    const argument = arguments_.shift()
    if (argument === "--channel") {
      const value = arguments_.shift()
      if (value !== "live" && value !== "latest") {
        throw new Error("--channel 必须是 live 或 latest")
      }
      if (channel !== undefined) throw new Error("--channel 不能重复")
      channel = value
    } else if (argument === "--version") {
      const value = arguments_.shift()
      if (value === undefined || value.startsWith("--")) {
        throw new Error("--version 需要版本号")
      }
      if (version !== undefined) throw new Error("--version 不能重复")
      version = value
    } else if (argument === "--entity") {
      const value = arguments_.shift()
      if (value === undefined || value.startsWith("--"))
        throw new Error("--entity 需要实体名")
      entities.push(value)
    } else {
      throw new Error(`未知参数：${argument}`)
    }
  }
  if (channel !== undefined && version !== undefined) {
    throw new Error("--channel 和 --version 互斥")
  }
  return {
    command: "fetch",
    entities,
    ...(channel === undefined ? {} : { channel }),
    ...(version === undefined ? {} : { version }),
  }
}

export function formatVersionMenu(manifest: NanokaManifest): string {
  const options = manifest.zzz.available.map((version, index) => {
    const markers = [
      version === manifest.zzz.live ? "live（默认）" : undefined,
      version === manifest.zzz.latest ? "latest" : undefined,
    ].filter((marker): marker is string => marker !== undefined)
    return `  ${index + 1}. ${version}${markers.length === 0 ? "" : `     ${markers.join("、")}`}`
  })
  return [
    "请选择要抓取的 Nanoka ZZZ 数据版本：",
    "",
    ...options,
    "",
    `输入序号或版本号，直接回车使用 ${manifest.zzz.live}：`,
  ].join("\n")
}

export function parseInteractiveSelection(
  input: string,
  manifest: NanokaManifest,
): string | undefined {
  const trimmed = input.trim()
  if (trimmed === "") {
    return manifest.zzz.available.includes(manifest.zzz.live)
      ? manifest.zzz.live
      : undefined
  }
  if (/^[1-9]\d*$/u.test(trimmed)) {
    return manifest.zzz.available[Number(trimmed) - 1]
  }
  return manifest.zzz.available.includes(trimmed) ? trimmed : undefined
}

export async function chooseVersionInteractively(
  manifest: NanokaManifest,
  input: NodeJS.ReadableStream = process.stdin,
  output: NodeJS.WritableStream = process.stdout,
): Promise<string> {
  const readline = createInterface({ input, output })
  try {
    output.write(`${formatVersionMenu(manifest)}\n`)
    while (true) {
      const answer = await readline.question("> ")
      const version = parseInteractiveSelection(answer, manifest)
      if (version !== undefined) return version
      output.write("输入无效，请输入列表序号或完整版本号。\n")
    }
  } finally {
    readline.close()
  }
}

export function formatFetchProgress(
  progress: FetchProgress,
): string | undefined {
  switch (progress.stage) {
    case "preparing":
      return `正在抓取实体：${progress.requestedEntities.join(", ")}`
    case "entity-discovered":
      return `${progress.entity}：已发现 ${progress.recordCount} 条记录，准备处理 ${progress.detailCount} 份语言详情…`
    case "entity-details":
      return progress.completed === progress.total ||
        progress.completed % 10 === 0
        ? `${progress.entity} 详情进度：${progress.completed}/${progress.total}`
        : undefined
  }
}

export function formatSnapshotSummary(
  heading: string,
  summary: SnapshotSummary,
): string {
  return [
    heading,
    `快照目录: ${summary.snapshotDirectory}`,
    `snapshotId: ${summary.snapshotId}`,
    `文件数: ${summary.fileCount}`,
  ].join("\n")
}

export async function run(
  arguments_: string[],
  terminal = {
    inputIsTTY: process.stdin.isTTY,
    outputIsTTY: process.stdout.isTTY,
  },
): Promise<void> {
  const parsed = parseArguments([...arguments_])

  if (parsed.command === "verify") {
    const summary = await verifyNanokaSnapshot({ version: parsed.version })
    process.stdout.write(
      `${formatSnapshotSummary(`Nanoka 快照校验通过：${parsed.version}`, summary)}\n`,
    )
    return
  }
  if (parsed.command === "seal") {
    const summary = await sealNanokaSnapshot({ version: parsed.version })
    process.stdout.write(
      `${formatSnapshotSummary(`Nanoka 快照封存完成：${parsed.version}`, summary)}\n`,
    )
    return
  }

  const policy = nanokaSourcePolicy
  const httpClient = new NanokaHttpClient(policy)
  process.stdout.write("正在获取 Nanoka 版本 manifest…\n")
  const { bytes: manifestBytes, manifest } = await fetchUpstreamManifest(
    policy,
    httpClient,
  )
  const selection: { version: string; selectedBy: VersionSelection } =
    parsed.channel !== undefined
      ? selectVersion(manifest, { channel: parsed.channel })
      : parsed.version !== undefined
        ? selectVersion(manifest, { version: parsed.version })
        : terminal.inputIsTTY && terminal.outputIsTTY
          ? {
              version: await chooseVersionInteractively(manifest),
              selectedBy: "interactive",
            }
          : selectVersion(manifest, { channel: "live" })
  const { version, selectedBy } = selection
  process.stdout.write(`已选择版本：${version}（${selectedBy}）\n`)

  const result = await fetchNanokaData({
    policy,
    httpClient,
    upstreamManifestBytes: manifestBytes,
    upstreamManifest: manifest,
    version,
    ...(parsed.entities.length === 0 ? {} : { entities: parsed.entities }),
    onProgress: (progress) => {
      const message = formatFetchProgress(progress)
      if (message !== undefined) process.stdout.write(`${message}\n`)
    },
  })
  process.stdout.write(
    [
      `Nanoka 快照写入完成：${version}`,
      ...result.entities.map(
        (entity) => `${entity}: ${result.recordCounts[entity]} 条记录`,
      ),
      `本次资源: ${result.fetchedAssetCount}`,
      `本次字节: ${result.fetchedBytes}`,
      `快照目录: ${result.snapshotDirectory}`,
      `snapshotId: ${result.snapshotId}`,
    ].join("\n") + "\n",
  )
}

const isMain =
  process.argv[1] !== undefined &&
  import.meta.url === pathToFileURL(process.argv[1]).href
if (isMain) {
  const fail = createCommandFailureHandler("Nanoka 数据源命令")
  let reportedOutputFailure = false
  process.stdout.on("error", (error: Error) => {
    // 继续监听后续进度写入，但同一输出故障只报告一次。
    if (reportedOutputFailure) return
    reportedOutputFailure = true
    fail(error)
  })
  run(process.argv.slice(2)).catch(fail)
}
