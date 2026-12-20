export type Element =
  | 'physical'
  | 'fire'
  | 'ice'
  | 'electric'
  | 'ether'
  | 'frost'
  | 'auric_ink'
  | 'wind'
  | 'lumen'
  | 'honed_edge'
  | 'genesis_flare'

export type Specialty =
  | 'attack'
  | 'stun'
  | 'anomaly'
  | 'support'
  | 'defense'
  | 'rupture'
  | 'vanguard'

export type DamageType =
  | 'regular_direct'
  | 'sheer'
  | 'sharpen'
  | 'anomaly'
  | 'disorder'
  | 'polarity_disorder'
  | 'anomaly_release'
  | 'turbulence'
  | 'radiance'
  | 'true_damage'

export type SkillTag =
  | 'basic'
  | 'dodge_counter'
  | 'dash'
  | 'quick_assist'
  | 'defensive_assist'
  | 'evasive_assist'
  | 'assist_follow_up'
  | 'special'
  | 'enhanced_special'
  | 'chain'
  | 'ultimate'
  | 'follow_up'
  | 'aftershock'
  | 'charged'
  | 'summon'
  | 'delayed'

export type EvidenceLevel =
  | 'verified_in_game'
  | 'consensus'
  | 'needs_verify'
  | 'provisional'

export type AgentSlot = 'first' | 'second' | 'third'

export type FieldMode = 'shiyu' | 'deadly_assault' | 'simulated_battle'

export type ImportFormat = 'auto' | 'enka' | 'drive-discs' | 'screenshot-draft' | 'youkai'

export type OptimizeObjective =
  | 'expected_damage'
  | 'displayed_damage'
  | 'daze'
  | 'buildup'

export type StatConstraintStage = 'pre_combat' | 'final'

export type StatKey =
  | 'pre_combat_hp'
  | 'combat_direct_hp'
  | 'pre_combat_hp_percent'
  | 'combat_direct_hp_percent'
  | 'pre_combat_attack'
  | 'combat_direct_attack'
  | 'pre_combat_attack_percent'
  | 'combat_direct_attack_percent'
  | 'pre_combat_defense'
  | 'combat_direct_defense'
  | 'pre_combat_defense_percent'
  | 'combat_direct_defense_percent'
  | 'pre_combat_impact'
  | 'combat_direct_impact'
  | 'pre_combat_impact_percent'
  | 'combat_direct_impact_percent'
  | 'pre_combat_crit_rate'
  | 'combat_direct_crit_rate'
  | 'pre_combat_crit_damage'
  | 'combat_direct_crit_damage'
  | 'pre_combat_penetration'
  | 'combat_direct_penetration'
  | 'pre_combat_penetration_rate'
  | 'combat_direct_penetration_rate'
  | 'pre_combat_defense_reduction'
  | 'combat_direct_defense_reduction'
  | 'pre_combat_defense_ignore'
  | 'combat_direct_defense_ignore'
  | 'pre_combat_resistance_penetration'
  | 'combat_direct_resistance_penetration'
  | 'pre_combat_damage_bonus'
  | 'combat_direct_damage_bonus'
  | 'pre_combat_physical_damage_bonus'
  | 'combat_direct_physical_damage_bonus'
  | 'pre_combat_fire_damage_bonus'
  | 'combat_direct_fire_damage_bonus'
  | 'pre_combat_ice_damage_bonus'
  | 'combat_direct_ice_damage_bonus'
  | 'pre_combat_electric_damage_bonus'
  | 'combat_direct_electric_damage_bonus'
  | 'pre_combat_ether_damage_bonus'
  | 'combat_direct_ether_damage_bonus'
  | 'pre_combat_wind_damage_bonus'
  | 'combat_direct_wind_damage_bonus'
  | 'pre_combat_lumen_damage_bonus'
  | 'combat_direct_lumen_damage_bonus'
  | 'pre_combat_sheer_force'
  | 'combat_direct_sheer_force'
  | 'pre_combat_sheer_force_percent'
  | 'combat_direct_sheer_force_percent'
  | 'pre_combat_sharp_crit_damage'
  | 'combat_direct_sharp_crit_damage'
  | 'pre_combat_anomaly_proficiency'
  | 'combat_direct_anomaly_proficiency'
  | 'pre_combat_anomaly_proficiency_percent'
  | 'combat_direct_anomaly_proficiency_percent'
  | 'pre_combat_anomaly_mastery'
  | 'combat_direct_anomaly_mastery'
  | 'pre_combat_anomaly_mastery_percent'
  | 'combat_direct_anomaly_mastery_percent'
  | 'pre_combat_energy_regen'
  | 'combat_direct_energy_regen'
  | 'pre_combat_energy_regen_percent'
  | 'combat_direct_energy_regen_percent'
  | (string & {})

export type NamedStatSheet = Partial<Record<StatKey, number>>

export interface BundleSummary {
  schema_version: number
  game_version: string
  snapshot_sha256: string
  agents: number
  w_engines: number
  drive_discs: number
  bangboos: number
  monsters: number
  boss_presets: number
  field_presets: number
  effects: number
  skills: number
}

export interface CatalogAgent {
  id: number
  name: string
  element: Element
  specialty: Specialty
  faction: string
  rarity: number
  max_potential: number
}

export interface CatalogWEngine {
  id: number
  name: string
  specialty: Specialty
  rarity: number
}

export interface CatalogDriveDisc {
  id: number
  name: string
}

export interface CatalogBangboo {
  id: number
  name: string
  rarity: number
}

export interface CatalogBossEncounter {
  enemy_preset_id: string
  stage_id: string
  room: string
  name: string
  level: number
  hp: number
  defense: number
  stun_threshold: number
  weakness: Element[]
  resistant: Element[]
}

export interface CatalogBossPreset {
  id: number
  name: string
  field_id: string
  encounters: CatalogBossEncounter[]
}

export interface CatalogIndex {
  schema_version: number
  game_version: string
  snapshot_sha256: string
  agents: CatalogAgent[]
  w_engines: CatalogWEngine[]
  drive_discs: CatalogDriveDisc[]
  bangboos: CatalogBangboo[]
  boss_presets: CatalogBossPreset[]
  hit_state_tags?: string[]
}

export interface AgentTraining {
  level: number
  promotion: number
  core_level: number
  mindscape: number
  potential: number
  skill_levels: Record<string, number>
}

export interface WEngineInput {
  engine: number
  level: number
  promotion: number
  refinement: number
}

export interface DiscStat {
  stat: StatKey
  value: number
}

export interface DiscPiece {
  set: number
  level: number
  rank: number
  main_stat: DiscStat
  sub_stats: DiscStat[]
}

export interface PanelInput {
  stats: NamedStatSheet | number[]
  equipped_set_counts: Record<string, number>
}

export interface DiscBuildInput {
  discs: [
    DiscPiece | null,
    DiscPiece | null,
    DiscPiece | null,
    DiscPiece | null,
    DiscPiece | null,
    DiscPiece | null,
  ]
}

export type AgentBuild =
  | { mode: 'panel'; input: PanelInput }
  | { mode: 'disc'; input: DiscBuildInput }

export interface AgentBuildInput {
  agent: number
  training: AgentTraining
  engine: WEngineInput | null
  build: AgentBuild
}

export interface BangbooInput {
  bangboo: number
  level: number
  promotion: number
  refinement: number
}

export interface TeamInput {
  first: AgentBuildInput
  second: AgentBuildInput | null
  third: AgentBuildInput | null
  bangboo: BangbooInput | null
}

export interface EnemyParameters {
  level: number
  hp: number
  defense: number
  weakness: Element[]
  damage_resistance: Partial<Record<Element, number>>
  anomaly_resistance: Partial<Record<Element, number>>
  daze_resistance: Partial<Record<Element, number>>
  anomaly_thresholds: Partial<Record<Element, number>>
  stun_threshold: number
  stun_duration_seconds: number
  damage_taken: number
  direct_damage_taken: number
  indirect_damage_taken: number
  stunned_multiplier: number
  unstunned_multiplier: number
}

export interface EnemyOverrides {
  level?: number | null
  hp?: number | null
  defense?: number | null
  weakness?: Element[] | null
  damage_resistance?: Partial<Record<Element, number>> | null
  anomaly_resistance?: Partial<Record<Element, number>> | null
  daze_resistance?: Partial<Record<Element, number>> | null
  anomaly_thresholds?: Partial<Record<Element, number>> | null
  stun_threshold?: number | null
  stun_duration_seconds?: number | null
  damage_taken?: number | null
  direct_damage_taken?: number | null
  indirect_damage_taken?: number | null
  stunned_multiplier?: number | null
  unstunned_multiplier?: number | null
}

export type EnemySpec =
  | { mode: 'preset'; input: { id: string; overrides: EnemyOverrides } }
  | { mode: 'custom'; input: EnemyParameters }

export interface FieldOverrides {
  season?: string | null
  stage?: string | null
  effects?: unknown[] | null
}

export type FieldSpec =
  | { mode: 'preset'; input: { id: string; overrides: FieldOverrides } }
  | {
      mode: 'custom'
      input: {
        name: string
        season?: string | null
        stage?: string | null
        effects: unknown[]
      }
    }

export interface HitAttribution {
  owner: AgentSlot
  anomaly_provider: AgentSlot | null
  anomaly_trigger: AgentSlot | null
}

export interface HitContext {
  state_tags?: string[]
  anomaly_element?: Element | null
  resistance_element?: Element | null
  remaining_seconds?: number | null
  buildup_threshold?: number | null
  contributions?: unknown[]
  radiance_samples?: Array<{ provider: AgentSlot; element: Element; snapshot?: unknown }>
  turbulence_coefficients?: unknown | null
  distance_multiplier?: number | null
  target_hp_ratio?: number | null
}

export interface ComboEntry {
  skill: number
  repetitions: number
  target_stunned: boolean
  attribution: HitAttribution
  include_delayed_damage: boolean
  include_secondary_damage: boolean
  context?: HitContext
}

export interface SkillComboSpec {
  hits: ComboEntry[]
}

export interface EntryControlOverride {
  enabled?: boolean | null
  stacks?: number | null
  parameters?: Record<string, number>
}

export interface BuffControlOverride {
  groups: Record<string, boolean>
  entries: Record<string, EntryControlOverride>
  custom_buffs: unknown[]
}

export interface CalculationInput {
  team: TeamInput
  enemy: EnemySpec
  field: FieldSpec | null
  combo: SkillComboSpec
  buffs: BuffControlOverride
  custom_skills: unknown[]
  policy?: Record<string, unknown>
}

export interface FastPath {
  damage: number
  displayed_damage: number
  daze: number
  buildup: number
}

export interface CritBranch {
  probability: number
  multiplier: number
}

export interface Zones {
  base: number
  multiplier: number
  damage_bonus: number
  crit: [CritBranch, CritBranch, CritBranch]
  defense: number
  resistance: number
  vulnerability: number
  stun: number
  special: number
  imbue: number
  sheer: number
  sharpen: number
  proficiency: number
  anomaly_level: number
  anomaly_bonus: number
  alteration: number
  special_level: number
}

export interface SegmentTrace {
  zones: Zones
  totals: FastPath
  element: Element
  anomaly_provider: AgentSlot | null
}

export interface BuffControl {
  enabled: boolean
  stacks: number
  parameters: Record<string, number>
}

export type Availability =
  | { kind: 'available' }
  | { kind: 'unavailable'; reason: string }
  | { kind: 'needs_evidence'; reason: string }

export type EffectSource =
  | { kind: 'agent'; slot: AgentSlot; id: number }
  | { kind: 'w_engine'; slot: AgentSlot; id: number }
  | { kind: 'drive_disc'; slot: AgentSlot; id: number }
  | { kind: 'bangboo'; id: number }
  | { kind: 'enemy'; id: number }
  | { kind: 'field'; id: string }
  | { kind: 'custom'; owner: AgentSlot | null; id: string }

export type StackingPolicy =
  | { kind: 'independent' }
  | { kind: 'once_per_source'; key: string }
  | { kind: 'once_per_source_element'; key: string }
  | { kind: 'exclusive'; key: string; priority: number }
  | { kind: 'stacks'; maximum: number; unique_key?: string | null }

export interface BuffEntry {
  id: string
  label: string
  source: EffectSource
  availability: Availability
  defaults: BuffControl
  control: BuffControl
  effect: {
    id: string
    evidence: EvidenceLevel
    stacking: StackingPolicy
    payload: { kind: string; value?: unknown }
  }
}

export interface BuffGroup {
  id: string
  label: string
  default_enabled: boolean
  entries: BuffEntry[]
}

export interface Panels {
  agents: [number[] | null, number[] | null, number[] | null]
  enemy: number[]
  bangboo: number[] | null
}

export interface PanelTrace {
  base: Panels
  pre_combat: Panels
  combat_before_conversion: Panels
  final_panels: Panels
}

export interface RadianceSampleTrace {
  provider: AgentSlot
  element: Element
  segment_start: number
  segment_end: number
  panels: PanelTrace
  effects: unknown[]
}

export interface HitTrace {
  skill: number
  name: string
  attribution: HitAttribution
  damage_type: DamageType
  element: Element
  source_effect: string | null
  delayed: boolean
  repetitions: number
  totals: FastPath
  segments: SegmentTrace[]
  panels: PanelTrace
  effects: unknown[]
  radiance_samples?: RadianceSampleTrace[]
}

export type VerificationNoticeKind = 'policy' | 'skill' | 'effect'

export interface VerificationNotice {
  id: string
  kind: VerificationNoticeKind
  evidence: EvidenceLevel
  title: string
  detail: string
}

export interface TracePath {
  totals: FastPath
  policy: Record<string, unknown>
  buff_groups: BuffGroup[]
  hits: HitTrace[]
  needs_verify: string[]
  verification_notices?: VerificationNotice[]
}

export interface ToggleDelta {
  id: string
  enabled: TracePath
  disabled: TracePath
  delta: FastPath
  relative_damage_percent: number | null
}

export interface AnalysisRequest {
  input: CalculationInput
  target_slot: AgentSlot
  substat_rolls: number
}

export interface PathBreakdown {
  damage: number
  share: number
}

export interface SubstatWeight {
  stat: StatKey
  added_value: number
  delta_damage: number
  relative_damage_percent: number | null
  normalized_weight: number
  delta_daze: number
  delta_buildup: number
}

export interface MainStatComparison {
  disc_slot: number
  current: DiscStat
  candidate: DiscStat
  damage: number
  delta_damage: number
  relative_damage_percent: number | null
}

export interface AnalysisReport {
  target_slot: AgentSlot
  substat_rolls: number
  baseline: FastPath
  damage_paths: Partial<Record<DamageType, PathBreakdown>>
  hits: unknown[]
  needs_verify: string[]
  verification_notices?: VerificationNotice[]
  substat_weights: SubstatWeight[]
  main_stat_comparisons: MainStatComparison[]
}

export interface InventoryDisc {
  id: string
  slot: number
  piece: DiscPiece
  equipped_by: number | null
  locked: boolean
  discarded?: boolean
}

export interface SetRequirement {
  set: number
  pieces: number
}

export interface StatMinimum {
  stat: StatKey
  stage: StatConstraintStage
  minimum: number
}

export interface OptimizerConstraints {
  required_sets: SetRequirement[]
  allowed_four_piece_sets: number[] | null
  require_four_piece: boolean
  main_stat_filters: Record<string, StatKey[]>
  stat_minimums: StatMinimum[]
  excluded_disc_ids: string[]
  respect_equipped_by_other_teammates: boolean
  min_level?: number | null
  exclude_discarded?: boolean
}

export interface OptimizeRequest {
  input: CalculationInput
  target_slot: AgentSlot
  inventory: InventoryDisc[]
  constraints: OptimizerConstraints
  objective: OptimizeObjective
  top_k: number
  max_evaluations: number | null
  enable_pruning: boolean
}

export interface LoadoutResult {
  rank: number
  disc_ids: [string, string, string, string, string, string]
  discs: [DiscPiece, DiscPiece, DiscPiece, DiscPiece, DiscPiece, DiscPiece]
  activated_sets: Record<string, number>
  totals: FastPath
  objective_value: number
  delta_vs_baseline: number | null
  relative_vs_baseline_percent: number | null
  target_pre_combat_stats: number[]
}

export interface SearchStats {
  input_discs: number
  discs_after_filters: [number, number, number, number, number, number]
  discs_after_pruning: [number, number, number, number, number, number]
  set_buckets_evaluated: number
  combinations_evaluated: number
  combinations_rejected_by_stat_minimums: number
  combinations_pruned_by_upper_bound: number
  truncated: boolean
}

export interface OptimizeReport {
  baseline: FastPath | null
  results: LoadoutResult[]
  stats: SearchStats
}

export interface ImportedAgent {
  name: string
  build: AgentBuildInput
}

export interface DiscRowIssue {
  slot: number
  line: number | null
  stat: StatKey
  message: string
}

export interface PanelStatCheck {
  stat: StatKey
  field: string
  reported: number
  computed: number
  delta: number
  tolerance: number
  matched: boolean
  hint?: string | null
}

export interface ScreenshotImportReport {
  agent: string
  agent_id: number
  mode: 'disc' | 'panel_fallback'
  status: 'verified' | 'mismatch' | 'unverified_no_panel' | 'panel_only'
  row_issues?: DiscRowIssue[]
  panel_checks?: PanelStatCheck[]
  review_items?: string[]
}

export interface InventorySourceMeta {
  kind: string
  session_id: string
  saved_revision: number
  scope_slots: number[]
  coverage_status: string
  slot_sources_slots: number[]
  captured_count: number
  excluded_count: number
  skipped_count: number
  unresolved_equipped_count: number
}

export interface ImportResult {
  agents: ImportedAgent[]
  inventory: InventoryDisc[]
  warnings: string[]
  reports?: ScreenshotImportReport[]
  inventory_source?: InventorySourceMeta | null
}

export interface RotationStepSummary {
  skill_id: number
  skill_name: string
  repetitions: number
  target_stunned: boolean
}

export interface RotationSummary {
  id: string
  name: string
  description: string
  hits: RotationStepSummary[]
}

export interface TeamPresetMemberRef {
  slot: AgentSlot
  agent_id: number
  agent_name: string
}

export interface TeamPresetSummary {
  id: string
  name: string
  description: string
  rotation_id: string
  members: TeamPresetMemberRef[]
}

export interface SkillUnlock {
  core_min?: number
  core_max?: number
  mindscape_min?: number
  mindscape_max?: number
  potential_min?: number
  potential_max?: number
}

export interface SkillSummary {
  id: number
  name: string
  damage_type: DamageType
  element: Element
  tags: SkillTag[]
  total_multiplier: number
  unlock?: SkillUnlock
}

export interface AgentPresetCatalog {
  agent: string
  agent_id: number
  rotations: RotationSummary[]
  teams: TeamPresetSummary[]
  skills: SkillSummary[]
}

export interface FieldEncounterSummary {
  enemy_preset_id: string
  name: string
  level: number
  hp: number
  defense: number
  weakness: Element[]
}

export interface FieldBuffGroupSummary {
  group_id: string
  short_id: string
  name: string
  label: string
  selectable: boolean
  default_enabled: boolean
}

export interface FieldStageSummary {
  id: string
  name: string | null
  level: number
  default_enemy: FieldEncounterSummary | null
  buff_groups: FieldBuffGroupSummary[]
}

export interface FieldPresetSummary {
  id: string
  mode: FieldMode
  name: string | null
  starts_at: string | null
  ends_at: string | null
  has_structured_rules: boolean
  stages: FieldStageSummary[]
}

export interface FieldPresetCatalog {
  presets: FieldPresetSummary[]
}

export interface PresetRequest {
  first: AgentBuildInput
  second?: AgentBuildInput | null
  third?: AgentBuildInput | null
  bangboo?: BangbooInput | null
  rotation?: string | null
  team?: string | null
  enemy?: string | null
  field?: FieldSpec | null
  field_buffs?: string[]
  target_stunned?: boolean | null
}

export interface TeamMemberSummary {
  slot: AgentSlot
  agent_id: number
  agent_name: string
  source: 'provided' | 'baseline_template'
}

export interface PresetOutput {
  agent: string
  agent_id: number
  rotation_id: string
  rotation_name: string
  description: string
  team_id?: string | null
  team_name?: string | null
  team_members: TeamMemberSummary[]
  enabled_buffs: string[]
  field_label?: string | null
  enemy_label: string
  input: CalculationInput
}
