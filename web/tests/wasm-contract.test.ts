import { createHash } from 'node:crypto'
import { existsSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { gunzipSync } from 'node:zlib'
import { describe, expect, it, vi } from 'vitest'
import { createDefaultCustomEnemy, createDefaultPanelBuild, useWorkbench } from '../src/composables/useWorkbench'
import {
  DENSE_STAT_INDEX,
  DENSE_STAT_SHEET_LENGTH,
  elementDamageBonusStat,
  readDenseStat,
  snapshotDensePanelToNamed,
} from '../src/constants/labels'
import { isGzipPayload, type BundleManifest } from '../src/services/bundleCache'
import { engineClient, type ActiveBundleInfo } from '../src/services/engineClient'
import {
  AUTOSAVE_SNAPSHOT_KEY,
  mergeInventory,
  resolveSameAccountEnkaPrefixMigration,
  sanitizeLegacyEnkaDiscId,
  sanitizeLegacyInventory,
  serializeSanitizedCalculationInput,
} from '../src/services/localStorageState'
import type {
  AgentPresetCatalog,
  AnalysisReport,
  BundleSummary,
  CatalogIndex,
  FieldPresetCatalog,
  ImportResult,
  InventoryDisc,
  OptimizeReport,
  PresetOutput,
  ToggleDelta,
  TracePath,
} from '../src/types/fairy'
import { FairyEngine, initSync } from '../src/wasm/fairy_wasm'

const wasmPath = resolve(import.meta.dirname, '../src/wasm/fairy_wasm_bg.wasm')
const localBundleDir = resolve(import.meta.dirname, '../.local-bundle')
const localManifestPath = resolve(localBundleDir, 'bundle-manifest.json')

const hasLocalBundle = existsSync(wasmPath) && existsSync(localManifestPath)

let initialized = false
function ensureWasmInit() {
  if (!initialized) {
    const wasmBytes = readFileSync(wasmPath)
    initSync({ module: wasmBytes })
    initialized = true
  }
}

function loadManifestAndBundle(): { manifest: BundleManifest; bytes: Uint8Array } {
  const manifest = JSON.parse(readFileSync(localManifestPath, 'utf8')) as BundleManifest
  expect(manifest.schema_version).toBe(1)
  expect(manifest.file).toMatch(/^bundle-3\.[34]\.[0-9a-f]{8}\.json\.gz$/)
  expect(manifest.sha256).toMatch(/^[0-9a-f]{64}$/)
  expect(['3.3', '3.4']).toContain(manifest.game_version)

  const bundlePath = resolve(localBundleDir, manifest.file)
  expect(existsSync(bundlePath)).toBe(true)
  const gz = readFileSync(bundlePath)
  expect(isGzipPayload(gz)).toBe(true)
  const bytes = new Uint8Array(gunzipSync(gz))
  const actualSha = createHash('sha256').update(bytes).digest('hex')
  expect(actualSha).toBe(manifest.sha256)
  return { manifest, bytes }
}

function loadLocalBundleBytes(): Uint8Array {
  return loadManifestAndBundle().bytes
}

describe('sanitized storage & legacy Enka UID migration', () => {
  it('migrates legacy plaintext Enka UID disc IDs deterministically without leaking UID', () => {
    const legacyId = 'enka:1009876543:556677'
    const cleaned1 = sanitizeLegacyEnkaDiscId(legacyId)
    const cleaned2 = sanitizeLegacyEnkaDiscId(legacyId)
    expect(cleaned1).toBe(cleaned2)
    expect(cleaned1).not.toContain('1009876543')
    expect(cleaned1).toMatch(/^enka:acct-[0-9a-f]{12}:556677$/)

    // Already-hashed and non-Enka IDs stay unchanged
    expect(sanitizeLegacyEnkaDiscId(cleaned1)).toBe(cleaned1)
    expect(sanitizeLegacyEnkaDiscId('disc-42')).toBe('disc-42')

    const sampleDisc: InventoryDisc = {
      id: legacyId,
      slot: 1,
      equipped_by: 1011,
      locked: false,
      piece: {
        set: 31000,
        level: 15,
        rank: 4,
        main_stat: { stat: 'pre_combat_hp', value: 2200 },
        sub_stats: [],
      },
    }
    const { cleaned, migrated } = sanitizeLegacyInventory([sampleDisc])
    expect(migrated).toBe(true)
    expect(cleaned[0].id).toBe(cleaned1)

    const canonical = { ...sampleDisc, id: 'enka:acct-2b607e1ed865:556677' }
    const other = { ...sampleDisc, id: sanitizeLegacyEnkaDiscId('enka:1009876544:556677') }
    const validEnkaPayload = JSON.stringify({
      uid: 1009876543,
      PlayerInfo: { ShowcaseDetail: { AvatarList: [] } },
    })
    expect(mergeInventory([...cleaned, other], [canonical], validEnkaPayload, 'enka')).toEqual([
      canonical,
      other,
    ])
    const spoofedPayload = JSON.stringify({ uid: 1009876543, PlayerInfo: {} })
    expect(resolveSameAccountEnkaPrefixMigration([canonical], validEnkaPayload, 'drive-discs')).toBeNull()
    expect(resolveSameAccountEnkaPrefixMigration([canonical], spoofedPayload, 'auto')).toBeNull()
    expect(mergeInventory([...cleaned, other], [canonical], spoofedPayload, 'drive-discs')).toEqual([
      ...cleaned,
      other,
      canonical,
    ])
  })
})

describe('fairy-wasm runtime smoke (bundle-free)', () => {
  it('initializes compiled WASM module and rejects malformed bundle bytes', () => {
    ensureWasmInit()
    expect(() => FairyEngine.from_bundle_bytes(new Uint8Array([123]))).toThrow()
  })
})

describe.skipIf(!hasLocalBundle)('fairy-wasm Rust <-> TypeScript contract', () => {
  it('validates isolated local manifest, catalog index, dense stat map, and full calc/analyze/optimize pipeline', () => {
    ensureWasmInit()
    const { manifest, bytes } = loadManifestAndBundle()
    const engine = FairyEngine.from_bundle_bytes(bytes)
    try {
      const summary = JSON.parse(engine.summary_json()) as BundleSummary
      expect(summary.game_version).toBe(manifest.game_version)
      const is34 = summary.game_version === '3.4'
      expect(['3.3', '3.4']).toContain(summary.game_version)
      expect(summary.schema_version).toBe(1)
      expect(summary.agents).toBe(is34 ? 65 : 62)
      expect(summary.w_engines).toBe(is34 ? 106 : 103)
      expect(summary.drive_discs).toBe(is34 ? 32 : 30)
      expect(summary.bangboos).toBe(is34 ? 44 : 42)
      expect(summary.boss_presets).toBe(is34 ? 53 : 50)

      const catalog = JSON.parse(engine.catalog_index_json()) as CatalogIndex
      expect(catalog.agents).toHaveLength(summary.agents)
      expect(catalog.w_engines).toHaveLength(summary.w_engines)
      expect(catalog.drive_discs).toHaveLength(summary.drive_discs)
      expect(catalog.bangboos).toHaveLength(summary.bangboos)
      expect(catalog.boss_presets).toHaveLength(summary.boss_presets)
      expect(catalog.boss_presets[0].encounters[0].enemy_preset_id).toContain('#')

      // Deadly Assault 3-choose-1 field presets
      const fields = JSON.parse(engine.list_field_presets(null)) as FieldPresetCatalog
      const daField = fields.presets.find((f) => f.mode === 'deadly_assault')
      expect(daField).toBeDefined()
      const stage = daField!.stages[0]
      const selectableBuffs = stage.buff_groups.filter((b) => b.selectable)
      expect(selectableBuffs.length).toBeGreaterThanOrEqual(2)

      // Agent preset catalog contract (BigInt u64)
      const agentId = catalog.agents.find((a) => a.id === 1091)?.id ?? catalog.agents[0].id
      const agentPresets = JSON.parse(
        engine.list_agent_presets(BigInt(agentId)),
      ) as AgentPresetCatalog
      expect(agentPresets.agent_id).toBe(agentId)
      expect(agentPresets.rotations.length).toBeGreaterThan(0)
      expect(agentPresets.skills.length).toBeGreaterThan(0)

      // Verify DENSE_STAT_INDEX exact alignment including sheer_force, sharp_crit_damage & elemental bonus
      const presetOutput = JSON.parse(
        engine.build_preset_input(
          JSON.stringify({
            first: {
              agent: agentId,
              training: {
                level: 60,
                promotion: 5,
                core_level: 6,
                mindscape: 0,
                potential: 0,
                skill_levels: { basic: 12, dodge: 12, assist: 12, special: 12, chain: 12 },
              },
              engine: null,
              build: {
                mode: 'panel',
                input: {
                  stats: {
                    pre_combat_hp: 12345,
                    pre_combat_attack: 3123,
                    pre_combat_defense: 876,
                    pre_combat_crit_rate: 0.77,
                    pre_combat_crit_damage: 1.65,
                    pre_combat_sheer_force: 2450,
                    pre_combat_sharp_crit_damage: 1.5,
                    pre_combat_anomaly_proficiency: 288,
                    pre_combat_anomaly_mastery: 145,
                    pre_combat_impact: 112,
                    pre_combat_energy_regen: 1.85,
                    pre_combat_damage_bonus: 0.35,
                    pre_combat_ice_damage_bonus: 0.3,
                  },
                  equipped_set_counts: {},
                },
              },
            },
            rotation: 'auto',
            field: {
              mode: 'preset',
              input: {
                id: daField!.id,
                overrides: { stage: stage.id },
              },
            },
            field_buffs: [selectableBuffs[0].short_id],
            enemy: stage.default_enemy ? 'stage' : 'boss-70',
          }),
        ),
      ) as PresetOutput

      // Verify mutually exclusive selectable buff selection in preset output
      expect(presetOutput.input.buffs.groups[selectableBuffs[0].group_id]).toBe(true)
      expect(presetOutput.input.buffs.groups[selectableBuffs[1].group_id]).not.toBe(true)

      const trace = JSON.parse(
        engine.evaluate_combo(JSON.stringify(presetOutput.input)),
      ) as TracePath
      expect(trace.totals.damage).toBeGreaterThan(0)
      expect(trace.hits.length).toBeGreaterThan(0)

      const preSheet = trace.hits[0].panels.pre_combat.agents[0]
      expect(preSheet).not.toBeNull()
      expect(preSheet).toHaveLength(DENSE_STAT_SHEET_LENGTH)
      expect(readDenseStat(preSheet, 'pre_combat_hp')).toBeCloseTo(12345, 2)
      expect(readDenseStat(preSheet, 'pre_combat_attack')).toBeCloseTo(3123, 2)
      expect(readDenseStat(preSheet, 'pre_combat_defense')).toBeCloseTo(876, 2)
      expect(readDenseStat(preSheet, 'pre_combat_crit_rate')).toBeCloseTo(0.77, 4)
      expect(readDenseStat(preSheet, 'pre_combat_crit_damage')).toBeCloseTo(1.65, 4)
      expect(readDenseStat(preSheet, 'pre_combat_sheer_force')).toBeCloseTo(2450, 2)
      expect(readDenseStat(preSheet, 'pre_combat_sharp_crit_damage')).toBeCloseTo(1.5, 4)
      expect(readDenseStat(preSheet, 'pre_combat_anomaly_proficiency')).toBeCloseTo(288, 2)
      expect(readDenseStat(preSheet, 'pre_combat_anomaly_mastery')).toBeCloseTo(145, 2)
      expect(readDenseStat(preSheet, 'pre_combat_impact')).toBeCloseTo(112, 2)
      expect(readDenseStat(preSheet, 'pre_combat_energy_regen')).toBeCloseTo(1.85, 2)
      expect(readDenseStat(preSheet, 'pre_combat_damage_bonus')).toBeCloseTo(0.35, 4)
      expect(readDenseStat(preSheet, 'pre_combat_ice_damage_bonus')).toBeCloseTo(0.3, 4)

      // Snapshot preserves explicit 0 values cleanly
      const snapped = snapshotDensePanelToNamed(preSheet)
      expect(snapped.pre_combat_penetration).toBe(0)
      expect(snapped.pre_combat_sheer_force).toBeCloseTo(2450, 2)
      expect(Object.keys(DENSE_STAT_INDEX).length).toBeGreaterThan(20)

      // Toggle diff
      const availableGroup = trace.buff_groups.find((g) =>
        g.entries.some((e) => e.availability.kind === 'available'),
      )
      expect(availableGroup).toBeDefined()
      const diff = JSON.parse(
        engine.evaluate_group_toggle_diff(JSON.stringify(presetOutput.input), availableGroup!.id),
      ) as ToggleDelta
      expect(diff.id).toBe(availableGroup!.id)

      // Analyze
      const report = JSON.parse(
        engine.analyze(
          JSON.stringify({
            input: presetOutput.input,
            target_slot: 'first',
            substat_rolls: 1,
          }),
        ),
      ) as AnalysisReport
      expect(report.substat_weights).toHaveLength(10)

      // Optimize
      const sampleDiscName = catalog.drive_discs[0].name
      const backupPayload = JSON.stringify({
        driveDiscs: [
          { id: 'd1', setName: sampleDiscName, slot: 1, rarity: 'S', level: 15, mainStat: { 生命值: 2200 }, subStats: [{ 暴击率: '4.8%' }, { 暴击伤害: '9.6%' }] },
          { id: 'd2', setName: sampleDiscName, slot: 2, rarity: 'S', level: 15, mainStat: { 攻击力: 316 }, subStats: [{ 暴击率: '4.8%' }, { '攻击力%': '6.0%' }] },
          { id: 'd3', setName: sampleDiscName, slot: 3, rarity: 'S', level: 15, mainStat: { 防御力: 184 }, subStats: [{ 暴击伤害: '9.6%' }, { '攻击力%': '6.0%' }] },
          { id: 'd4', setName: sampleDiscName, slot: 4, rarity: 'S', level: 15, mainStat: { 暴击率: '24.0%' }, subStats: [{ 暴击伤害: '9.6%' }, { '攻击力%': '6.0%' }] },
          { id: 'd5', setName: sampleDiscName, slot: 5, rarity: 'S', level: 15, mainStat: { '攻击力%': '30.0%' }, subStats: [{ 暴击率: '4.8%' }, { 暴击伤害: '9.6%' }] },
          { id: 'd6', setName: sampleDiscName, slot: 6, rarity: 'S', level: 15, mainStat: { '攻击力%': '30.0%' }, subStats: [{ 暴击率: '4.8%' }, { 暴击伤害: '9.6%' }] },
        ],
      })
      const imported = JSON.parse(engine.import_json(backupPayload, 'auto')) as ImportResult
      expect(imported.inventory).toHaveLength(6)

      const optReport = JSON.parse(
        engine.optimize(
          JSON.stringify({
            input: presetOutput.input,
            target_slot: 'first',
            inventory: imported.inventory,
            constraints: {
              required_sets: [],
              allowed_four_piece_sets: null,
              require_four_piece: true,
              main_stat_filters: {},
              stat_minimums: [],
              excluded_disc_ids: [],
              respect_equipped_by_other_teammates: false,
            },
            objective: 'expected_damage',
            top_k: 5,
            max_evaluations: null,
            enable_pruning: true,
          }),
        ),
      ) as OptimizeReport
      expect(optReport.results).toHaveLength(1)
      expect(optReport.results[0].objective_value).toBeGreaterThan(0)

      const exportedText = serializeSanitizedCalculationInput(presetOutput.input)
      expect(exportedText).not.toContain('PlayerInfo')
    } finally {
      engine.free()
    }
  })

  it('keeps Remiel’s weakness and radiance samples consistent when switching bosses', () => {
    ensureWasmInit()
    const engine = FairyEngine.from_bundle_bytes(loadLocalBundleBytes())
    try {
      const catalog = JSON.parse(engine.catalog_index_json()) as CatalogIndex
      const build = (id: number) => createDefaultPanelBuild(id, catalog.agents.find(a => a.id === id))
      const request = { first: build(1581), second: build(1011), rotation: 'radiance-burst' }
      const preset = (enemy: string) => JSON.parse(
        engine.build_preset_input(JSON.stringify({ ...request, enemy })),
      ) as PresetOutput
      const normal = preset('boss-70').input
      const weak = preset('boss-70-weak').input
      const switched = JSON.parse(engine.evaluate_workbench(JSON.stringify(normal), 'boss-70-weak'))
      expect(switched.enemy).toEqual(weak.enemy)
      expect(switched.enemy.input.damage_resistance).toEqual({ electric: -0.2 })
      expect(switched.trace.totals).toEqual(JSON.parse(engine.evaluate_combo(JSON.stringify(weak))).totals)
      expect(switched.trace.totals.damage).toBeCloseTo(
        JSON.parse(engine.evaluate_combo(JSON.stringify(normal))).totals.damage * 1.2, 5,
      )
    } finally {
      engine.free()
    }
  })

  it('redacts Enka account UID through fairy-wasm import_json with deterministic hashed prefix', () => {
    ensureWasmInit()
    const engine = FairyEngine.from_bundle_bytes(loadLocalBundleBytes())
    try {
      const syntheticUid = '1009876543'
      const showcase = {
        uid: syntheticUid,
        PlayerInfo: {
          Nickname: 'ShouldNeverAppear',
          ShowcaseDetail: {
            AvatarList: [
              {
                Id: 1011,
                Level: 60,
                PromotionLevel: 6,
                CoreSkillEnhancement: 6,
                SkillLevelList: [
                  { Index: 0, Level: 12 },
                  { Index: 1, Level: 12 },
                  { Index: 2, Level: 12 },
                  { Index: 3, Level: 12 },
                  { Index: 6, Level: 12 },
                ],
                EquippedList: [
                  {
                    Slot: 1,
                    Equipment: {
                      Uid: '9988771',
                      SetId: 31000,
                      Rarity: 4,
                      Level: 15,
                      MainPropertyList: [{ PropertyId: 11103, PropertyValue: 550 }],
                      RandomPropertyList: [],
                    },
                  },
                ],
              },
            ],
          },
        },
      }
      const rawOut = engine.import_json(JSON.stringify(showcase), 'enka')
      expect(rawOut).not.toContain(syntheticUid)
      expect(rawOut).not.toContain('ShouldNeverAppear')

      const parsed = JSON.parse(rawOut) as ImportResult
      expect(parsed.agents).toHaveLength(1)
      expect(parsed.inventory).toHaveLength(1)
      expect(parsed.inventory[0].id).toBe('enka:acct-2b607e1ed865:9988771')

      // Spoofed drive-discs payload with uid + PlayerInfo is accepted by WASM drive-discs
      // importer as-is, yet MUST NEVER trigger same-account Enka prefix migration in TS.
      const spoofedDriveDiscsPayload = JSON.stringify({
        uid: '1009876543',
        PlayerInfo: {},
        discs: [
          {
            id: 'enka:acct-aaaaaaaaaaaa:104',
            slot: 4,
            equipped_by: 1091,
            locked: false,
            piece: {
              set: 32700,
              level: 15,
              rank: 4,
              main_stat: { stat: 'pre_combat_crit_rate', value: 0.24 },
              sub_stats: [{ stat: 'pre_combat_crit_damage', value: 0.096 }],
            },
          },
        ],
      })
      const spoofedImported = JSON.parse(
        engine.import_json(spoofedDriveDiscsPayload, 'drive-discs'),
      ) as ImportResult
      expect(spoofedImported.inventory).toHaveLength(1)
      expect(spoofedImported.inventory[0].id).toBe('enka:acct-aaaaaaaaaaaa:104')
      expect(
        resolveSameAccountEnkaPrefixMigration(
          spoofedImported.inventory,
          spoofedDriveDiscsPayload,
          'drive-discs',
        ),
      ).toBeNull()
      expect(
        resolveSameAccountEnkaPrefixMigration(
          spoofedImported.inventory,
          spoofedDriveDiscsPayload,
          'auto',
        ),
      ).toBeNull()
    } finally {
      engine.free()
    }
  })

  it('evaluates Rupture (仪玄) non-zero sheer damage and Vanguard (克拉蕾) double sharp crit in default panel mode', () => {
    ensureWasmInit()
    const engine = FairyEngine.from_bundle_bytes(loadLocalBundleBytes())
    try {
      const catalog = JSON.parse(engine.catalog_index_json()) as CatalogIndex

      // 1. Rupture: 仪玄 (1371)
      const yixuan = catalog.agents.find((a) => a.id === 1371)
      expect(yixuan).toBeDefined()
      expect(yixuan!.specialty).toBe('rupture')
      expect(elementDamageBonusStat(yixuan!.element)).toBe('pre_combat_ether_damage_bonus')

      const yixuanBuild = createDefaultPanelBuild(yixuan!.id, yixuan)
      const yixuanPreset = JSON.parse(
        engine.build_preset_input(
          JSON.stringify({ first: yixuanBuild, rotation: 'auto', enemy: 'boss-70' }),
        ),
      ) as PresetOutput
      const yixuanTrace = JSON.parse(
        engine.evaluate_combo(JSON.stringify(yixuanPreset.input)),
      ) as TracePath
      expect(yixuanTrace.totals.damage).toBeGreaterThan(10_000)
      expect(yixuanTrace.hits.some((h) => h.damage_type === 'sheer' && h.totals.damage > 0)).toBe(
        true,
      )

      // 2. Vanguard: 克拉蕾 (1611)
      const klare = catalog.agents.find((a) => a.id === 1611)
      expect(klare).toBeDefined()
      expect(klare!.specialty).toBe('vanguard')

      const klareBuild = createDefaultPanelBuild(klare!.id, klare)
      const klarePreset = JSON.parse(
        engine.build_preset_input(
          JSON.stringify({ first: klareBuild, rotation: 'auto', enemy: 'boss-70' }),
        ),
      ) as PresetOutput
      const klareTrace = JSON.parse(
        engine.evaluate_combo(JSON.stringify(klarePreset.input)),
      ) as TracePath
      expect(klareTrace.totals.damage).toBeGreaterThan(10_000)

      const sharpenHit = klareTrace.hits.find((h) => h.damage_type === 'sharpen')
      expect(sharpenHit).toBeDefined()
      const seg = sharpenHit!.segments[0]
      // Default panel crit_rate = 125%, sharp_crit_damage = 150% -> 一次锐暴 (75%) + 二次锐暴 (25%)
      expect(seg.zones.crit[1].probability).toBeGreaterThan(0)
      expect(seg.zones.crit[2].probability).toBeGreaterThan(0)
      expect(seg.zones.crit[2].multiplier).toBeGreaterThan(seg.zones.crit[1].multiplier)

      // 3. 3.4 GenesisFlare Vanguard (挽昼 1601), Electric Anomaly (卡芙卡 1651) & Ether Defense (知更鸟 1661)
      const summary = JSON.parse(engine.summary_json()) as BundleSummary
      if (summary.game_version === '3.4') {
        const sunbringer = catalog.agents.find((a) => a.id === 1601)
        expect(sunbringer).toBeDefined()
        expect(sunbringer!.element).toBe('genesis_flare')
        expect(sunbringer!.specialty).toBe('vanguard')
        expect(elementDamageBonusStat(sunbringer!.element)).toBe('pre_combat_fire_damage_bonus')
        const sbBuild = createDefaultPanelBuild(sunbringer!.id, sunbringer!)
        const sbPreset = JSON.parse(
          engine.build_preset_input(
            JSON.stringify({ first: sbBuild, rotation: 'auto', enemy: 'boss-70' }),
          ),
        ) as PresetOutput
        const sbTrace = JSON.parse(
          engine.evaluate_combo(JSON.stringify(sbPreset.input)),
        ) as TracePath
        expect(sbTrace.totals.damage).toBeGreaterThan(10_000)
        expect(
          sbTrace.hits.some(
            (h) => h.damage_type === 'sharpen' && h.element === 'genesis_flare' && h.totals.damage > 0,
          ),
        ).toBe(true)
        expect(sbTrace.needs_verify).toEqual([])
        expect(sbTrace.verification_notices).toEqual([])

        const kafka = catalog.agents.find((a) => a.id === 1651)
        expect(kafka).toBeDefined()
        expect(kafka!.element).toBe('electric')
        expect(kafka!.specialty).toBe('anomaly')
        const kBuild = createDefaultPanelBuild(kafka!.id, kafka!)
        const kPreset = JSON.parse(
          engine.build_preset_input(
            JSON.stringify({ first: kBuild, rotation: 'auto', enemy: 'boss-70' }),
          ),
        ) as PresetOutput
        const kTrace = JSON.parse(
          engine.evaluate_combo(JSON.stringify(kPreset.input)),
        ) as TracePath
        expect(kTrace.totals.damage).toBeGreaterThan(10_000)
        expect(
          kTrace.hits.some((h) => h.damage_type === 'polarity_disorder' && h.totals.damage > 0),
        ).toBe(true)
        expect(kTrace.needs_verify).toContain('policy/anomaly_attribution_and_additional_multiplier')
        expect(
          kTrace.verification_notices?.some(
            (n) =>
              n.id === 'policy/anomaly_attribution_and_additional_multiplier' &&
              n.evidence === 'needs_verify' &&
              n.title.length > 0 &&
              n.detail.length > 0,
          ),
        ).toBe(true)

        const robin = catalog.agents.find((a) => a.id === 1661)
        expect(robin).toBeDefined()
        expect(robin!.element).toBe('ether')
        expect(robin!.specialty).toBe('defense')
      }
    } finally {
      engine.free()
    }
  })

  it('round-trips and refreshes sanitized workbench snapshots with identical real WASM results across panel & Enka disc modes', async () => {
    ensureWasmInit()
    const { manifest, bytes } = loadManifestAndBundle()
    const engine = FairyEngine.from_bundle_bytes(bytes)
    const storage = new Map<string, string>()
    vi.stubGlobal('localStorage', {
      get length() {
        return storage.size
      },
      clear: () => storage.clear(),
      getItem: (key: string) => storage.get(key) ?? null,
      key: (idx: number) => Array.from(storage.keys())[idx] ?? null,
      removeItem: (key: string) => {
        storage.delete(key)
      },
      setItem: (key: string, val: string) => {
        storage.set(key, String(val))
      },
    })

    try {
      const summary = JSON.parse(engine.summary_json()) as BundleSummary
      const catalog = JSON.parse(engine.catalog_index_json()) as CatalogIndex
      const fields = JSON.parse(engine.list_field_presets(null)) as FieldPresetCatalog
      const activeBundle: ActiveBundleInfo = {
        summary,
        catalog,
        fields,
        contentSha256: manifest.sha256,
        sourceKind: 'file',
        sourceLabel: manifest.file,
        fromCache: false,
      }

      vi.spyOn(engineClient, 'autoLoadBundle').mockResolvedValue(activeBundle)
      vi.spyOn(engineClient, 'evaluateCombo').mockImplementation(async (input, boss) =>
        JSON.parse(engine.evaluate_workbench(JSON.stringify(input), boss)),
      )
      vi.spyOn(engineClient, 'buildPresetInput').mockImplementation(async (request) =>
        JSON.parse(engine.build_preset_input(JSON.stringify(request))),
      )
      vi.spyOn(engineClient, 'listAgentPresets').mockImplementation(async (id) =>
        JSON.parse(engine.list_agent_presets(BigInt(id))),
      )
      vi.spyOn(engineClient, 'importJson').mockImplementation(async (payload, format) =>
        JSON.parse(engine.import_json(payload, format)),
      )

      const store = useWorkbench()
      await store.bootBundle()

      // 1. Import an Enka showcase (with raw UID & nickname) -> disc mode on slot 1 + panel mode on slot 2
      const syntheticUid = '1009876543'
      const showcase = {
        uid: syntheticUid,
        PlayerInfo: {
          Nickname: 'ShouldNeverAppear',
          ShowcaseDetail: {
            AvatarList: [
              {
                Id: 1091,
                Level: 60,
                PromotionLevel: 6,
                CoreSkillEnhancement: 6,
                SkillLevelList: [
                  { Index: 0, Level: 12 },
                  { Index: 1, Level: 12 },
                  { Index: 2, Level: 12 },
                  { Index: 3, Level: 12 },
                  { Index: 6, Level: 12 },
                ],
                EquippedList: [
                  {
                    Slot: 1,
                    Equipment: {
                      Uid: '9988771',
                      SetId: 32700,
                      Rarity: 4,
                      Level: 15,
                      MainPropertyList: [{ PropertyId: 11103, PropertyValue: 550 }],
                      RandomPropertyList: [],
                    },
                  },
                ],
              },
            ],
          },
        },
      }
      const imported = await store.runImportJson(JSON.stringify(showcase), 'enka', 'replace-inventory')
      expect(imported.agents).toHaveLength(1)
      expect(store.inventoryDiscs.value).toHaveLength(1)

      await store.applyImportedAgentToSlot('first', imported.agents[0])
      await store.selectAgentForSlot('second', 1011)
      if (store.calcInput.value!.team.second?.build.mode === 'panel') {
        ;(store.calcInput.value!.team.second.build.input.stats as Record<string, number>).pre_combat_attack = 2650
      }

      // Customize combo + custom enemy + buff toggle override
      await store.setComboMode('custom')
      store.calcInput.value!.combo.hits[0].repetitions = 2
      store.calcInput.value!.combo.hits[0].target_stunned = true
      store.enemyUiMode.value = 'custom'
      store.customEnemy.value = { ...createDefaultCustomEnemy(), defense: 1120, stunned_multiplier: 1.8 }
      store.calcInput.value!.field = null
      store.calcInput.value!.enemy = { mode: 'custom', input: { ...store.customEnemy.value } }
      await store.runEvaluateNow()

      const availableGroup = store.trace.value!.buff_groups.find((g) =>
        g.entries.some((e) => e.availability.kind === 'available'),
      )
      expect(availableGroup).toBeDefined()
      store.calcInput.value!.buffs.groups[availableGroup!.id] = false
      await store.runEvaluateNow()

      const expectedTotals = { ...store.trace.value!.totals }
      expect(expectedTotals.damage).toBeGreaterThan(0)

      // Export & verify zero sensitive data leakage
      const snapshotJson = store.buildSanitizedSnapshotJson()!
      expect(snapshotJson).not.toContain(syntheticUid)
      expect(snapshotJson).not.toContain('ShouldNeverAppear')
      expect(snapshotJson).not.toContain('PlayerInfo')
      expect(snapshotJson).not.toContain('enka:')
      expect(snapshotJson).not.toContain('inventory')

      const rawAutosave = storage.get(AUTOSAVE_SNAPSHOT_KEY)!
      expect(rawAutosave).toBeDefined()
      expect(rawAutosave).not.toContain(syntheticUid)
      expect(rawAutosave).not.toContain('ShouldNeverAppear')
      expect(rawAutosave).not.toContain('enka:')

      // Mutate current build & verify damage changes, then import snapshot back -> exact same WASM totals
      store.calcInput.value!.combo.hits[0].repetitions = 5
      await store.runEvaluateNow()
      expect(store.trace.value!.totals.damage).not.toBeCloseTo(expectedTotals.damage, 2)

      await store.importBuildSnapshotJson(snapshotJson)
      expect(store.trace.value!.totals).toEqual(expectedTotals)
      expect(store.calcInput.value!.team.first.build.mode).toBe('disc')
      expect(store.calcInput.value!.team.second?.build.mode).toBe('panel')
      expect(store.enemyUiMode.value).toBe('custom')
      expect(store.customEnemy.value.defense).toBe(1120)

      // Simulate page refresh -> autosave restores exact same WASM totals
      const refreshed = useWorkbench()
      await refreshed.bootBundle()
      expect(refreshed.trace.value!.totals).toEqual(expectedTotals)
      expect(refreshed.calcInput.value!.team.first.build.mode).toBe('disc')
      expect(refreshed.calcInput.value!.team.second?.build.mode).toBe('panel')
      expect(refreshed.comboMode.value).toBe('custom')
      expect(refreshed.calcInput.value!.buffs.groups[availableGroup!.id]).toBe(false)

      // Tamper with an unknown buff group -> real WASM evaluation rejects without clobbering valid state
      const tampered = JSON.parse(snapshotJson)
      tampered.input.buffs.groups['first/nonexistent.group'] = true
      await expect(refreshed.importBuildSnapshotJson(JSON.stringify(tampered))).rejects.toThrow('不支持的增益组')
      expect(refreshed.trace.value!.totals).toEqual(expectedTotals)
      expect(refreshed.evalError.value).toBeNull()

      // Finding 5 (real WASM): policy.discs accepted by WASM must be stripped from export & autosave
      ;(refreshed.calcInput.value! as unknown as { policy: Record<string, unknown> }).policy = {
        penetration_cap: 0.95,
        discs: [{ id: 'enka:1009876543:999', slot: 1 }],
      }
      await refreshed.runEvaluateNow()
      expect(refreshed.buildSanitizedSnapshotJson()!).not.toContain('1009876543')
      expect(storage.get(AUTOSAVE_SNAPSHOT_KEY)!).not.toContain('1009876543')

      // Finding 5/7/8 (real WASM): contract-driven dynamic key, state_tag, parameter, inactive rotation & stage checks
      expect(catalog.hit_state_tags).toContain('target.shocked')
      const baseSnapObj = JSON.parse(snapshotJson)

      const withBadSkillKey = structuredClone(baseSnapObj)
      withBadSkillKey.input.team.first.training.skill_levels['uid:1009876543'] = 1
      await expect(refreshed.importBuildSnapshotJson(JSON.stringify(withBadSkillKey))).rejects.toThrow('不支持的技能组键')

      const withLegacyEnkaTag = structuredClone(baseSnapObj)
      withLegacyEnkaTag.input.combo.hits[0].context = { state_tags: ['legacy_enka:1009876543:12'] }
      await expect(refreshed.importBuildSnapshotJson(JSON.stringify(withLegacyEnkaTag))).rejects.toThrow('状态标签格式无效')

      const withUnknownSnakeTag = structuredClone(baseSnapObj)
      withUnknownSnakeTag.input.combo.hits[0].context = { state_tags: ['uid_1009876543'] }
      await expect(refreshed.importBuildSnapshotJson(JSON.stringify(withUnknownSnakeTag))).rejects.toThrow('不支持的状态标签')

      const withValidRuleTag = structuredClone(baseSnapObj)
      withValidRuleTag.input.combo.hits[0].context = { state_tags: ['target.shocked'] }
      await refreshed.importBuildSnapshotJson(JSON.stringify(withValidRuleTag))
      expect(refreshed.calcInput.value!.combo.hits[0].context?.state_tags).toEqual(['target.shocked'])

      const firstAvailableEntry = availableGroup!.entries.find((e) => e.availability.kind === 'available')
      if (firstAvailableEntry) {
        const withUnknownParam = structuredClone(baseSnapObj)
        withUnknownParam.input.buffs.entries[firstAvailableEntry.id] = { parameters: { uid_leak: 1 } }
        await expect(refreshed.importBuildSnapshotJson(JSON.stringify(withUnknownParam))).rejects.toThrow('不支持的增益参数')
      }

      const withMissingCustomRot = structuredClone(baseSnapObj)
      withMissingCustomRot.workbench.combo_mode = 'custom'
      withMissingCustomRot.workbench.selected_rotation_id = 'missing'
      await expect(refreshed.importBuildSnapshotJson(JSON.stringify(withMissingCustomRot))).rejects.toThrow('不适用于当前 1 号位代理人')

      const withEmptyStageInCustom = structuredClone(baseSnapObj)
      withEmptyStageInCustom.workbench.enemy_ui_mode = 'custom'
      withEmptyStageInCustom.workbench.selected_field_id = fields.presets[0].id
      withEmptyStageInCustom.workbench.selected_stage_id = ''
      withEmptyStageInCustom.workbench.selected_field_buff_ids = []
      await expect(refreshed.importBuildSnapshotJson(JSON.stringify(withEmptyStageInCustom))).rejects.toThrow('关卡阶段')

      // Finding 5 (round 3a, real WASM): legacy CalculationInput with unknown buff parameter uid must be rejected,
      // while valid legacy CalculationInput imports and re-exports cleanly as a valid v1 snapshot.
      if (firstAvailableEntry) {
        const legacyWithUidParam = structuredClone(baseSnapObj.input)
        legacyWithUidParam.buffs.entries[firstAvailableEntry.id] = { parameters: { uid: 1009876543 } }
        await expect(refreshed.importBuildSnapshotJson(JSON.stringify(legacyWithUidParam))).rejects.toThrow('不支持的增益参数')

        const validLegacy = structuredClone(baseSnapObj.input)
        validLegacy.buffs.entries[firstAvailableEntry.id] = { enabled: true }
        const importedValidLegacy = await refreshed.importBuildSnapshotJson(JSON.stringify(validLegacy))
        expect(importedValidLegacy.legacy).toBe(true)
        const reexportedFromLegacy = refreshed.buildSanitizedSnapshotJson()!
        await expect(refreshed.importBuildSnapshotJson(reexportedFromLegacy)).resolves.toMatchObject({ legacy: false })
      }

      // Finding 5 (round 3b, real WASM): agent 1641 charred-anomaly custom_skills[0].name tampered with uid must never leak
      // while normal round-trip preserves exact WASM totals across both v1 snapshot and legacy CalculationInput.
      const fioniPreset = JSON.parse(
        engine.build_preset_input(
          JSON.stringify({
            first: createDefaultPanelBuild(1641, catalog.agents.find((a) => a.id === 1641)),
            rotation: 'charred-anomaly',
            enemy: 'boss-70',
          }),
        ),
      ) as PresetOutput
      expect(fioniPreset.input.custom_skills.length).toBeGreaterThan(0)
      const directFioniEval = JSON.parse(
        engine.evaluate_combo(JSON.stringify(fioniPreset.input)),
      ) as TracePath
      const fioniSnap = {
        ...baseSnapObj,
        input: structuredClone(fioniPreset.input),
        workbench: {
          ...baseSnapObj.workbench,
          combo_mode: 'preset' as const,
          selected_rotation_id: 'charred-anomaly',
          enemy_ui_mode: 'boss' as const,
          selected_boss_key: 'boss-70',
          selected_field_id: '',
          selected_stage_id: '',
          selected_field_buff_ids: [],
        },
      }
      fioniSnap.input.field = null
      ;(fioniSnap.input.custom_skills[0] as Record<string, unknown>).name = 'uid:1009876543'
      await refreshed.importBuildSnapshotJson(JSON.stringify(fioniSnap))
      expect(refreshed.trace.value!.totals).toEqual(directFioniEval.totals)
      const exportedFioni = refreshed.buildSanitizedSnapshotJson()!
      expect(exportedFioni).not.toContain('1009876543')
      expect(storage.get(AUTOSAVE_SNAPSHOT_KEY)!).not.toContain('1009876543')
      // Legacy CalculationInput with tampered custom_skills[0].name also never leaks UID
      const legacyFioni = structuredClone(fioniSnap.input)
      await refreshed.importBuildSnapshotJson(JSON.stringify(legacyFioni))
      expect(refreshed.trace.value!.totals).toEqual(directFioniEval.totals)
      expect(refreshed.buildSanitizedSnapshotJson()!).not.toContain('1009876543')
      expect(storage.get(AUTOSAVE_SNAPSHOT_KEY)!).not.toContain('1009876543')

      // Finding 9 (round 3, real WASM): missing selectable field buff override key must be rejected when default_enabled != UI selection
      const daField = fields.presets.find((f) => f.mode === 'deadly_assault')!
      const daStage = daField.stages[0]
      const daSelectable = daStage.buff_groups.find((b) => b.selectable && !b.default_enabled)!
      const daPreset = JSON.parse(
        engine.build_preset_input(
          JSON.stringify({
            first: createDefaultPanelBuild(1091, catalog.agents.find((a) => a.id === 1091)),
            rotation: 'frost-burst',
            field: { mode: 'preset', input: { id: daField.id, overrides: { stage: daStage.id } } },
            field_buffs: [daSelectable.short_id],
            enemy: daStage.default_enemy ? 'stage' : 'boss-70',
          }),
        ),
      ) as PresetOutput
      const validDaSnap = {
        ...baseSnapObj,
        input: structuredClone(daPreset.input),
        workbench: {
          ...baseSnapObj.workbench,
          combo_mode: 'preset' as const,
          selected_rotation_id: 'frost-burst',
          enemy_ui_mode: 'field' as const,
          selected_field_id: daField.id,
          selected_stage_id: daStage.id,
          selected_field_buff_ids: [daSelectable.short_id],
        },
      }
      // Normal path: explicit override succeeds and round-trips
      await refreshed.importBuildSnapshotJson(JSON.stringify(validDaSnap))
      const daDamageWithBuff = refreshed.trace.value!.totals.damage
      expect(daDamageWithBuff).toBeGreaterThan(0)
      // Counterexample: delete the selected buff's override key while keeping UI selected -> rejected, state preserved
      const missingOverrideSnap = structuredClone(validDaSnap)
      delete missingOverrideSnap.input.buffs.groups[daSelectable.group_id]
      await expect(refreshed.importBuildSnapshotJson(JSON.stringify(missingOverrideSnap))).rejects.toThrow('开关状态与增益覆盖不一致')
      expect(refreshed.trace.value!.totals.damage).toBe(daDamageWithBuff)

      // Restore refreshed to Miyabi custom build before Finding 4 test
      await refreshed.importBuildSnapshotJson(snapshotJson)

      // Finding 4 (real WASM): editing level while switching Miyabi -> Nicole in custom mode still cleans up Miyabi skills
      let resolveNicole!: (val: AgentPresetCatalog) => void
      vi.spyOn(engineClient, 'listAgentPresets').mockImplementationOnce(
        () => new Promise((resolve) => { resolveNicole = resolve }),
      )
      const switchToNicole = refreshed.selectAgentForSlot('first', 1031)
      refreshed.updateAgentLevel('first', 50)
      resolveNicole(JSON.parse(engine.list_agent_presets(BigInt(1031))) as AgentPresetCatalog)
      await switchToNicole
      await refreshed.runEvaluateNow()
      expect(refreshed.evalError.value).toBeNull()
      expect(refreshed.calcInput.value!.team.first.agent).toBe(1031)
      expect(refreshed.calcInput.value!.team.first.training.level).toBe(50)
      expect(refreshed.trace.value!.totals.damage).toBeGreaterThan(0)
    } finally {
      vi.unstubAllGlobals()
      vi.restoreAllMocks()
      engine.free()
    }
  })

  it('cleans up orphaned custom_skills on teammate removal/swap in custom mode while preserving valid skills and strict ownership import check', async () => {
    ensureWasmInit()
    const { manifest, bytes } = loadManifestAndBundle()
    const engine = FairyEngine.from_bundle_bytes(bytes)
    const storage = new Map<string, string>()
    vi.stubGlobal('localStorage', {
      get length() {
        return storage.size
      },
      clear: () => storage.clear(),
      getItem: (k: string) => storage.get(k) ?? null,
      key: (idx: number) => Array.from(storage.keys())[idx] ?? null,
      removeItem: (k: string) => {
        storage.delete(k)
      },
      setItem: (k: string, v: string) => {
        storage.set(k, String(v))
      },
    } as Storage)

    try {
      const summary = JSON.parse(engine.summary_json()) as BundleSummary
      const catalog = JSON.parse(engine.catalog_index_json()) as CatalogIndex
      const fields = JSON.parse(engine.list_field_presets(null)) as FieldPresetCatalog
      const activeBundle: ActiveBundleInfo = {
        summary,
        catalog,
        fields,
        contentSha256: manifest.sha256,
        sourceKind: 'same-origin',
        sourceLabel: manifest.file,
        fromCache: false,
      }

      vi.spyOn(engineClient, 'autoLoadBundle').mockResolvedValue(activeBundle)
      vi.spyOn(engineClient, 'listAgentPresets').mockImplementation(async (agentId) =>
        JSON.parse(engine.list_agent_presets(BigInt(agentId))) as AgentPresetCatalog,
      )
      vi.spyOn(engineClient, 'buildPresetInput').mockImplementation(async (req) =>
        JSON.parse(engine.build_preset_input(JSON.stringify(req))) as PresetOutput,
      )
      vi.spyOn(engineClient, 'evaluateCombo').mockImplementation(async (input, boss) => {
        const resolved = structuredClone(input)
        if (boss) {
          resolved.enemy = { mode: 'preset', input: { id: boss, overrides: {} } }
        }
        const raw = JSON.parse(engine.evaluate_combo(JSON.stringify(resolved))) as TracePath
        const validGroupIds = new Set(raw.buff_groups.map((g) => g.id))
        const validEntryIds = new Set(raw.buff_groups.flatMap((g) => g.entries.map((e) => e.id)))
        return {
          enemy: resolved.enemy,
          buffs: {
            groups: Object.fromEntries(
              Object.entries(resolved.buffs.groups).filter(([k]) => validGroupIds.has(k)),
            ),
            entries: Object.fromEntries(
              Object.entries(resolved.buffs.entries).filter(([k]) => validEntryIds.has(k)),
            ),
            custom_buffs: [],
          },
          trace: raw,
        }
      })

      const store = useWorkbench()
      await store.bootBundle()
      await store.selectAgentForSlot('first', 1641)
      await store.selectAgentForSlot('second', 1561)
      await store.selectRotationPreset('charred-anomaly')
      await store.setComboMode('custom')
      await store.runEvaluateNow()

      const damageWithVelina = store.trace.value!.totals.damage
      expect(damageWithVelina).toBeGreaterThan(0)
      expect(
        store.calcInput.value!.custom_skills.some((s) => (s as { owner: number }).owner === 1561),
      ).toBe(true)

      // Finding 10: remove teammate 2 (Velina 1561) in custom mode -> orphaned custom skill must be cleaned up
      await store.removeTeammate('second')
      await store.runEvaluateNow()

      const damageAfterRemove = store.trace.value!.totals.damage
      expect(store.evalError.value).toBeNull()
      expect(damageAfterRemove).toBeGreaterThan(0)
      expect(damageAfterRemove).toBeLessThan(damageWithVelina)
      expect(store.calcInput.value!.team.second).toBeNull()
      expect(
        store.calcInput.value!.custom_skills.some((s) => (s as { owner: number }).owner === 1641),
      ).toBe(true)
      expect(
        store.calcInput.value!.custom_skills.some((s) => (s as { owner: number }).owner === 1561),
      ).toBe(false)

      // Export, autosave, and refresh restore must all succeed with identical results
      const exportedAfterRemove = store.buildSanitizedSnapshotJson()!
      expect(exportedAfterRemove).toBeTruthy()
      const autosavedRaw = storage.get(AUTOSAVE_SNAPSHOT_KEY)!
      expect(autosavedRaw).toBeTruthy()
      expect(JSON.parse(autosavedRaw).input.team.second).toBeNull()

      const refreshed = useWorkbench()
      await refreshed.bootBundle()
      expect(refreshed.snapshotError.value).toBeNull()
      expect(refreshed.calcInput.value!.team.second).toBeNull()
      expect(refreshed.trace.value!.totals).toEqual(store.trace.value!.totals)

      // Swapping slot 2 from Velina (1561) to Nicole (1031) in custom mode also cleans up 1561 custom skill
      await store.setComboMode('preset')
      await store.selectAgentForSlot('second', 1561)
      await store.selectRotationPreset('charred-anomaly')
      await store.setComboMode('custom')
      await store.selectAgentForSlot('second', 1031)
      await store.runEvaluateNow()
      expect(store.evalError.value).toBeNull()
      expect(
        store.calcInput.value!.custom_skills.some((s) => (s as { owner: number }).owner === 1641),
      ).toBe(true)
      expect(
        store.calcInput.value!.custom_skills.some((s) => (s as { owner: number }).owner === 1561),
      ).toBe(false)
      const exportedAfterSwap = store.buildSanitizedSnapshotJson()!
      expect(exportedAfterSwap).toBeTruthy()
      const refreshedSwap = useWorkbench()
      await refreshedSwap.bootBundle()
      expect(refreshedSwap.snapshotError.value).toBeNull()
      expect(refreshedSwap.calcInput.value!.team.second?.agent).toBe(1031)
      expect(refreshedSwap.trace.value!.totals).toEqual(store.trace.value!.totals)

      // Finding 12 (real WASM): unrelated slot edit must preserve unreferenced custom_skills of in-team agents
      await store.setComboMode('preset')
      await store.selectAgentForSlot('second', 1561)
      await store.selectRotationPreset('charred-anomaly')
      await store.setComboMode('custom')
      const fioniCustomSkill = store.calcInput.value!.custom_skills.find(
        (s) => (s as { owner: number }).owner === 1641,
      ) as { id: number; owner: number } | undefined
      expect(fioniCustomSkill?.id).toBe(30016410)
      const hitIdxToRemove = store.calcInput.value!.combo.hits.findIndex(
        (h) => h.skill === 30016410,
      )
      expect(hitIdxToRemove).toBeGreaterThanOrEqual(0)
      store.removeCustomHit(hitIdxToRemove)
      await store.runEvaluateNow()
      const exportedUnref = store.buildSanitizedSnapshotJson()!
      await store.importBuildSnapshotJson(exportedUnref)
      expect(
        store.calcInput.value!.custom_skills.map((s) => (s as { id: number }).id),
      ).toEqual([30016410, 30015610])

      // Add Nicole (1031) into empty slot 3 -> Fioni (1641) is still in team so 30016410 must be preserved
      await store.selectAgentForSlot('third', 1031)
      await store.runEvaluateNow()
      expect(store.evalError.value).toBeNull()
      const exportedAfterSlot3 = store.buildSanitizedSnapshotJson()!
      const parsedAfterSlot3 = JSON.parse(exportedAfterSlot3)
      expect(
        parsedAfterSlot3.input.custom_skills.map((s: { id: number }) => s.id),
      ).toEqual([30016410, 30015610])

      const refreshedSlot3 = useWorkbench()
      await refreshedSlot3.bootBundle()
      expect(refreshedSlot3.snapshotError.value).toBeNull()
      expect(
        refreshedSlot3.calcInput.value!.custom_skills.map((s) => (s as { id: number }).id),
      ).toEqual([30016410, 30015610])
      expect(refreshedSlot3.trace.value!.totals).toEqual(store.trace.value!.totals)

      // Strict import ownership validation must remain intact
      const tamperedOrphan = JSON.parse(exportedAfterRemove)
      tamperedOrphan.input.custom_skills.push({
        id: 30015610,
        owner: 1561,
        name: '维琳娜·乱流',
        damage_type: 'turbulence',
        element: 'fire',
        tags: [],
        training_group: null,
        required_anomaly_element: null,
        segments: [{ multiplier: 1 }],
      })
      await expect(store.importBuildSnapshotJson(JSON.stringify(tamperedOrphan))).rejects.toThrow(
        '不在当前队伍中',
      )
    } finally {
      vi.unstubAllGlobals()
      vi.restoreAllMocks()
      engine.free()
    }
  })

  const bundle33Path = resolve(localBundleDir, 'bundle-3.3.json.gz')
  it.skipIf(!existsSync(bundle33Path))(
    'normalizes inactive 3.4-only boss selection when switching to 3.3 bundle while keeping strict import validation',
    async () => {
      ensureWasmInit()
      const { manifest: manifest34, bytes: bytes34 } = loadManifestAndBundle()
      const bytes33 = new Uint8Array(gunzipSync(readFileSync(bundle33Path)))
      const sha33 = createHash('sha256').update(bytes33).digest('hex')

      const engine34 = FairyEngine.from_bundle_bytes(bytes34)
      const engine33 = FairyEngine.from_bundle_bytes(bytes33)
      const storage = new Map<string, string>()
      vi.stubGlobal('localStorage', {
        get length() {
          return storage.size
        },
        clear: () => storage.clear(),
        getItem: (k: string) => storage.get(k) ?? null,
        key: (idx: number) => Array.from(storage.keys())[idx] ?? null,
        removeItem: (k: string) => {
          storage.delete(k)
        },
        setItem: (k: string, v: string) => {
          storage.set(k, String(v))
        },
      } as Storage)

      try {
        const makeActiveBundle = (
          eng: FairyEngine,
          sha: string,
          label: string,
        ): ActiveBundleInfo => ({
          summary: JSON.parse(eng.summary_json()) as BundleSummary,
          catalog: JSON.parse(eng.catalog_index_json()) as CatalogIndex,
          fields: JSON.parse(eng.list_field_presets(null)) as FieldPresetCatalog,
          contentSha256: sha,
          sourceKind: 'same-origin',
          sourceLabel: label,
          fromCache: false,
        })

        const bundle34 = makeActiveBundle(engine34, manifest34.sha256, manifest34.file)
        const bundle33 = makeActiveBundle(engine33, sha33, 'bundle-3.3.json.gz')

        const bossIds33 = new Set(
          bundle33.catalog.boss_presets.flatMap((p) => p.encounters.map((e) => e.enemy_preset_id)),
        )
        const exclusive34BossId = bundle34.catalog.boss_presets
          .flatMap((p) => p.encounters.map((e) => e.enemy_preset_id))
          .find((id) => !bossIds33.has(id))
        expect(exclusive34BossId).toBeTruthy()

        let currentEngine: FairyEngine = engine34
        let currentBundle: ActiveBundleInfo = bundle34

        vi.spyOn(engineClient, 'autoLoadBundle').mockImplementation(async () => currentBundle)
        vi.spyOn(engineClient, 'getActiveBundleInfo').mockImplementation(() => currentBundle)
        vi.spyOn(engineClient, 'loadFromFile').mockImplementation(async () => {
          currentEngine = engine33
          currentBundle = bundle33
          return bundle33
        })
        vi.spyOn(engineClient, 'listAgentPresets').mockImplementation(async (agentId) =>
          JSON.parse(currentEngine.list_agent_presets(BigInt(agentId))) as AgentPresetCatalog,
        )
        vi.spyOn(engineClient, 'buildPresetInput').mockImplementation(async (req) =>
          JSON.parse(currentEngine.build_preset_input(JSON.stringify(req))) as PresetOutput,
        )
        vi.spyOn(engineClient, 'evaluateCombo').mockImplementation(async (input, boss) => {
          const resolved = structuredClone(input)
          if (boss) {
            resolved.enemy = { mode: 'preset', input: { id: boss, overrides: {} } }
          }
          const raw = JSON.parse(currentEngine.evaluate_combo(JSON.stringify(resolved))) as TracePath
          const validGroupIds = new Set(raw.buff_groups.map((g) => g.id))
          const validEntryIds = new Set(raw.buff_groups.flatMap((g) => g.entries.map((e) => e.id)))
          return {
            enemy: resolved.enemy,
            buffs: {
              groups: Object.fromEntries(
                Object.entries(resolved.buffs.groups).filter(([k]) => validGroupIds.has(k)),
              ),
              entries: Object.fromEntries(
                Object.entries(resolved.buffs.entries).filter(([k]) => validEntryIds.has(k)),
              ),
              custom_buffs: [],
            },
            trace: raw,
          }
        })

        // Step 1: Boot 3.4 and select 3.4-only boss
        const store = useWorkbench()
        await store.bootBundle()
        store.enemyUiMode.value = 'boss'
        store.selectedBossKey.value = exclusive34BossId!
        store.applyFieldAndEnemyToInput()
        await store.runEvaluateNow()
        expect(store.selectedBossKey.value).toBe(exclusive34BossId)

        // Step 2: Load 3.3 bundle and edit first agent level to 55
        await store.loadBundleFromFile({ name: 'bundle-3.3.json.gz' } as File)
        expect(store.bundleInfo.value?.summary.game_version).toBe('3.3')
        expect(store.enemyUiMode.value).toBe('field')
        store.updateAgentLevel('first', 55)
        await store.runEvaluateNow()
        expect(store.evalError.value).toBeNull()
        expect(store.selectedBossKey.value).toBe('boss-70')

        // Export, autosave, and refresh restore on 3.3 must all succeed with identical results
        const exported33 = store.buildSanitizedSnapshotJson()!
        expect(exported33).toBeTruthy()
        const autosaved33 = storage.get(AUTOSAVE_SNAPSHOT_KEY)!
        expect(autosaved33).toBeTruthy()
        expect(JSON.parse(autosaved33).bundle.game_version).toBe('3.3')
        expect(JSON.parse(autosaved33).input.team.first.training.level).toBe(55)

        const refreshed33 = useWorkbench()
        await refreshed33.bootBundle()
        expect(refreshed33.snapshotError.value).toBeNull()
        expect(refreshed33.calcInput.value!.team.first.training.level).toBe(55)
        expect(refreshed33.trace.value!.totals).toEqual(store.trace.value!.totals)

        // Strict import validation must still reject a 3.3 snapshot tampered with the 3.4-only boss
        const tamperedBoss = JSON.parse(exported33)
        tamperedBoss.workbench.selected_boss_key = exclusive34BossId
        await expect(
          refreshed33.importBuildSnapshotJson(JSON.stringify(tamperedBoss)),
        ).rejects.toThrow('不在当前运行包中')
      } finally {
        vi.unstubAllGlobals()
        vi.restoreAllMocks()
        engine34.free()
        engine33.free()
      }
    },
  )
})
