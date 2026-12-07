import {
  type FavoriteKey,
  type FavoriteModel,
  favoriteId,
  favoriteKey,
  favoritePath,
  optionsSignature,
  parseFavorites,
  sameFavorite
} from '../../../../src/renderer/components/chat/agent-model-selector/favorite-models'
import {
  type SaveState,
  setupPhase
} from '../../../../src/renderer/components/chat/agent-model-selector/provider-setup'
import { effortGrid } from '../../../../src/renderer/components/chat/agent-model-selector/SelectorFooter'
import {
  type AgentTab,
  agentGroup,
  agentTabSelected,
  agentTabViewId,
  agentTrackCapacity,
  armableConfigId,
  buildAgentTabs,
  type CatalogModel,
  capabilitySummary,
  catalogFromPersisted,
  catalogFromSessionState,
  editButtonAccessibleName,
  entryDisableReason,
  favoriteRowName,
  groupAgentTabs,
  isContextOption,
  isInstalledTab,
  type ModelCatalog,
  modelMatches,
  orderAgentTabs,
  resolveFavorites,
  rowAccessibleName,
  rowHasDescription,
  rowTooltip,
  rowTooltipDescription,
  snapshotEffortLabel,
  snapshotMatches,
  splitAgentTabs,
  splitContextOption,
  stableAgentTabs,
  tabTrackCapacity
} from '../../../../src/renderer/components/chat/agent-model-selector/selector-model'
import {
  composerOptionControls,
  isFastModeEnabled,
  oppositeFastModeValue
} from '../../../../src/renderer/components/chat/chat-input-bar-config'
import type { StoredAgentConfig } from '../../../../src/renderer/lib/acp-agents-persistence'
import type {
  AgentCapabilities,
  SessionConfigOption,
  SessionModelState,
  SessionModeState
} from '../../../../src/renderer/lib/acp-api'
import type { PrepareChatError } from '../../../../src/renderer/lib/agents/acp-spawn-errors'
import type { SupportedAcpAgentEntry } from '../../../../src/renderer/lib/agents/supported-acp-agents'
import type { PersistedModelCatalog } from '../../../../src/shared/types/persistence.types'
import type { Scenario, StoreRecorder, VectorEvent } from '../record'

/**
 * Pure functions of the composer's agent and model selector: `selector-model.ts`,
 * `favorite-models.ts`, `provider-setup.ts`, `chat-input-bar-config.ts`, and
 * `SelectorFooter.tsx`. `tests/selector.rs` replays every step against
 * `model::selector`.
 */
export const selectorRecorder: StoreRecorder = {
  store: 'selector',
  sources: [
    'src/renderer/components/chat/agent-model-selector/selector-model.ts',
    'src/renderer/components/chat/agent-model-selector/favorite-models.ts',
    'src/renderer/components/chat/agent-model-selector/provider-setup.ts',
    'src/renderer/components/chat/chat-input-bar-config.ts',
    'src/renderer/components/chat/agent-model-selector/SelectorFooter.tsx'
  ],
  reset() {},
  seed() {},
  snapshot() {
    return null
  },
  dispatch({ action, args }) {
    switch (action) {
      case 'rowAccessibleName':
        return rowAccessibleName(args[0] as { name: string; agentName?: string })
      case 'rowTooltip':
        return rowTooltip(args[0] as { name: string; agentName?: string; details?: string })
      case 'rowTooltipDescription':
        return rowTooltipDescription(
          args[0] as { agentName?: string; agentInName: boolean; details?: string }
        )
      case 'rowHasDescription':
        return rowHasDescription(args[0] as string)
      case 'editButtonAccessibleName':
        return editButtonAccessibleName(
          args[0] as { name: string; thinking?: string; sections: string; inFavorites?: boolean }
        )
      case 'capabilitySummary':
        return capabilitySummary(args[0] as AgentCapabilities | null)
      case 'catalogFromSessionState':
        return catalogFromSessionState(
          args[0] as SessionModelState | null,
          args[1] as SessionConfigOption[] | null
        )
      case 'catalogFromPersisted':
        return catalogFromPersisted(args[0] as PersistedModelCatalog | null)
      case 'armableConfigId':
        return armableConfigId(
          args[0] as SupportedAcpAgentEntry,
          args[1] as readonly { id: string }[]
        )
      case 'entryDisableReason':
        return entryDisableReason(args[0] as SupportedAcpAgentEntry)
      case 'agentTabSelected':
        return agentTabSelected(args[0] as AgentTab, args[1] as string | null)
      case 'agentTabViewId':
        return agentTabViewId(args[0] as AgentTab, args[1] as string | null)
      case 'isInstalledTab':
        return isInstalledTab(args[0] as AgentTab)
      case 'agentGroup':
        return agentGroup(
          args[0] as AgentTab,
          args[1] as readonly { id: string }[],
          args[2] as string | null
        )
      case 'stableAgentTabs': {
        const res = withRecordLocale(() =>
          stableAgentTabs(args[0] as Parameters<typeof stableAgentTabs>[0])
        )
        return {
          visible: res.visible.map((t) => ({ configId: t.configId, name: t.name })),
          overflow: res.overflow.map((t) => ({ configId: t.configId, name: t.name }))
        }
      }
      case 'buildAgentTabs': {
        const res = buildAgentTabs(args[0] as Parameters<typeof buildAgentTabs>[0])
        return {
          visible: res.visible.map((t) => ({ configId: t.configId, name: t.name })),
          overflow: res.overflow.map((t) => ({ configId: t.configId, name: t.name }))
        }
      }
      case 'orderAndSplit': {
        const { tabs, configs, currentConfigId, capacity } = args[0] as {
          tabs: AgentTab[]
          configs: readonly { id: string }[]
          currentConfigId: string | null
          capacity: number
        }
        const groupOf = (t: AgentTab) => agentGroup(t, configs, currentConfigId)
        const ordered = withRecordLocale(() => orderAgentTabs(tabs, groupOf))
        const split = splitAgentTabs(ordered, capacity, groupOf)
        const grouped = groupAgentTabs(split.overflow, groupOf)
        return {
          ordered: ordered.map((t) => t.configId),
          visible: split.visible.map((t) => t.configId),
          groups: grouped.map((g) => ({
            group: g.group,
            label: g.label,
            ids: g.tabs.map((t) => t.configId)
          }))
        }
      }
      case 'tabTrackCapacity':
        return tabTrackCapacity(args[0] as number, args[1] as number, args[2] as number)
      case 'agentTrackCapacity':
        return agentTrackCapacity(
          args[0] as { rail: 'top' | 'left'; touch: boolean; width: number | null }
        )
      case 'modelMatches':
        return modelMatches(args[0] as CatalogModel, args[1] as string)
      case 'isContextOption':
        return isContextOption(args[0] as SessionConfigOption)
      case 'splitContextOption': {
        const res = splitContextOption(args[0] as SessionConfigOption[])
        return {
          context: res.context?.id ?? null,
          rest: res.rest.map((o) => o.id)
        }
      }
      case 'optionsSignature':
        return optionsSignature(args[0] as Record<string, string> | undefined)
      case 'favoriteKey':
        return favoriteKey(
          args[0] as string,
          args[1] as string,
          args[2] as Record<string, string> | undefined
        )
      case 'favoritePath':
        return favoritePath(args[0] as FavoriteKey)
      case 'favoriteId':
        return favoriteId(args[0] as FavoriteKey)
      case 'sameFavorite':
        return sameFavorite(args[0] as FavoriteKey, args[1] as FavoriteKey)
      case 'parseFavorites':
        return parseFavorites(args[0] as string | null)
      case 'snapshotEffortLabel':
        return snapshotEffortLabel(
          args[0] as Record<string, string> | undefined,
          args[1] as SessionConfigOption[]
        )
      case 'resolveFavorites': {
        const { favorites, catalogs, installedIds, optionsByConfig } = args[0] as {
          favorites: FavoriteModel[]
          catalogs: Record<string, ModelCatalog | null>
          installedIds: string[]
          optionsByConfig: Record<string, SessionConfigOption[]>
        }
        const installed = new Set(installedIds)
        return resolveFavorites(
          favorites,
          (id) => catalogs[id] ?? null,
          (id) => installed.has(id),
          (id) => optionsByConfig[id] ?? []
        ).map((item) => ({
          configId: item.configId,
          modelId: item.modelId,
          label: item.label,
          rowName: favoriteRowName(item.model.name, item.label)
        }))
      }
      case 'snapshotMatches':
        return snapshotMatches(
          args[0] as Record<string, string> | undefined,
          args[1] as Record<string, string>
        )
      case 'setupPhase':
        return setupPhase(
          args[0] as {
            stored: boolean
            save: SaveState
            modelsKnown: boolean
            prepareError: PrepareChatError | null
          }
        )
      case 'composerOptionControls': {
        const res = composerOptionControls(
          args[0] as {
            models: SessionModelState | null
            modes: SessionModeState | null
            configOptions: SessionConfigOption[]
          }
        )
        return {
          modelId: res.modelOption?.id ?? null,
          modelSource: res.modelSource,
          thoughtId: res.thoughtLevel?.id ?? null,
          fastId: res.fastMode?.id ?? null,
          fastEnabled: res.fastMode ? isFastModeEnabled(res.fastMode) : null,
          fastOpposite: res.fastMode ? oppositeFastModeValue(res.fastMode) : null,
          modelConfigIds: res.modelConfig.map((o) => o.id),
          genericIds: res.genericOptions.map((o) => o.id)
        }
      }
      case 'effortGrid':
        return effortGrid(args[0] as number)
      default:
        throw new Error(`selector has no action ${action}`)
    }
  }
}

const read = (action: string, ...args: unknown[]): VectorEvent & { query: true } => ({
  action,
  args,
  query: true
})

const cfg = (id: string, name: string): StoredAgentConfig => ({
  id,
  name,
  command: 'agent',
  args: [],
  env: {},
  allowTerminal: false
})

const entry = (
  id: string,
  name: string,
  status: SupportedAcpAgentEntry['status'],
  config: StoredAgentConfig | null,
  extra: Partial<SupportedAcpAgentEntry> = {}
): SupportedAcpAgentEntry => ({
  id,
  configId: `acp-registry:${id}`,
  agent: { id, name, version: '1.0.0', description: '', distribution: {} },
  config,
  status,
  install: null,
  manualInstall: null,
  runtimeLauncher: null,
  unavailableReason: null,
  ...extra
})

const claudeCfg = cfg('acp-registry:claude-acp', 'Claude Code')
const codexCfg = cfg('acp-registry:codex-acp', 'Codex')
const openCodeLegacyCfg = cfg('acp-registry:opencode-v2', 'OpenCode (legacy ID)')
const claudeEntry = entry('claude-acp', 'Claude Code', 'ready', claudeCfg)
const codexEntry = entry('codex-acp', 'Codex', 'ready', codexCfg)
const geminiEntry = entry('gemini', 'Gemini CLI', 'ready', cfg('acp-registry:gemini', 'Gemini CLI'))
const cursorEntry = entry('cursor', 'Cursor', 'install-required', null)
const openCodeEntry = entry(
  'opencode',
  'OpenCode',
  'ready',
  cfg('acp-registry:opencode', 'OpenCode')
)
const runtimeEntry = entry('pi-acp', 'Pi', 'needs-runtime', null, { runtimeLauncher: 'uvx' })
const manualEntry = entry('hermes', 'Hermes', 'manual-install', null)
const unavailEntry = entry('win-only', 'WinOnly', 'unavailable', null, {
  unavailableReason: 'macOS only'
})

const effortOption: SessionConfigOption = {
  id: 'reasoning_effort',
  name: 'Reasoning effort',
  category: 'thought_level',
  type: 'select',
  currentValue: 'high',
  options: [
    { value: 'low', name: 'Low' },
    { value: 'medium', name: 'Medium' },
    { value: 'high', name: 'High' }
  ]
}

const fastOption: SessionConfigOption = {
  id: 'fast_mode',
  name: 'Fast mode',
  category: 'model_config',
  type: 'select',
  currentValue: 'on',
  options: [
    { value: 'off', name: 'Off' },
    { value: 'on', name: 'On' }
  ]
}

const contextOption: SessionConfigOption = {
  id: 'context_window',
  name: 'Context',
  category: 'model_config',
  type: 'select',
  currentValue: '1m',
  options: [
    { value: '200k', name: '200K' },
    { value: '1m', name: '1M' }
  ]
}

// Names that exercise ICU base-strength ordering: accents, case, expansions (Æ, ß),
// letters ICU keeps separate (ı, Þ) and punctuation before digits before letters.
/**
 * `orderAgentTabs` calls `localeCompare` with the host's default locale. The vectors pin
 * root-like English collation, so a host with another default (Swedish sorts `Ö` after `z`)
 * records the same order the Rust port implements. The pin holds only while `run` orders
 * tabs (directly, or through `stableAgentTabs`): the rest of the process keeps the host's
 * own `localeCompare`.
 */
const RECORD_LOCALE = 'en'
function withRecordLocale<T>(run: () => T): T {
  const hostLocaleCompare = String.prototype.localeCompare
  String.prototype.localeCompare = function (
    this: string,
    that: string,
    locales?: string | string[],
    options?: Intl.CollatorOptions
  ): number {
    return hostLocaleCompare.call(this, that, locales ?? RECORD_LOCALE, options)
  }
  try {
    return run()
  } finally {
    String.prototype.localeCompare = hostLocaleCompare
  }
}

const BASE_SORT_NAMES = [
  'Zed',
  'Øresund',
  'oak',
  'Ozone',
  'Æther',
  'adder',
  'afar',
  'Straße',
  'strasse',
  'strbt',
  'Łódź',
  'lodz',
  'Lp',
  'dad',
  'Đuro',
  'Due',
  'Ðx',
  'Þor',
  'zz',
  'a-b',
  'a b',
  'a1',
  'a:b',
  'a_b',
  'ab',
  'Claude Code',
  'Claude-Code',
  'Claude2',
  'Ilk',
  'ıla',
  'iz',
  'Éclair',
  'eagle',
  'Apple',
  'ébène',
  'Ölberg',
  'Çava',
  'cello'
]

export const selectorScenarios: Scenario[] = [
  {
    name: 'names_tooltips_and_capabilities',
    steps: [
      read('rowAccessibleName', { name: '  Opus 4.6  ' }),
      read('rowAccessibleName', { name: 'GPT-5', agentName: 'Codex' }),
      read('rowTooltip', { name: '  Opus  ', agentName: 'Claude', details: 'Deep reasoning' }),
      read('rowTooltip', { name: 'Opus' }),
      read('rowTooltipDescription', { agentName: 'Codex', agentInName: true, details: 'Fast' }),
      read('rowTooltipDescription', { agentName: 'Codex', agentInName: false }),
      read('rowTooltipDescription', { agentName: 'Codex', agentInName: true }),
      read('rowHasDescription', ' '),
      read('rowHasDescription', 'Fast'),
      read('editButtonAccessibleName', {
        name: ' Opus ',
        thinking: 'High',
        sections: 'Thinking and Fast mode',
        inFavorites: false
      }),
      read('editButtonAccessibleName', {
        name: 'Opus',
        sections: 'Context and Fast mode',
        inFavorites: true
      }),
      read('capabilitySummary', null),
      read('capabilitySummary', {
        promptCapabilities: { image: true, audio: false, embeddedContext: true }
      }),
      read('capabilitySummary', {
        promptCapabilities: { image: false },
        mcpCapabilities: { http: true, sse: true }
      }),
      read('capabilitySummary', { mcpCapabilities: { http: false, sse: false } })
    ]
  },
  {
    name: 'catalogs_and_option_controls',
    steps: [
      read(
        'catalogFromSessionState',
        {
          currentModelId: 'hermes-3',
          availableModels: [
            { modelId: 'hermes-3', name: 'Hermes 3', description: 'Legacy model' },
            { modelId: 'hermes-mini', name: 'Hermes Mini' }
          ]
        },
        null
      ),
      read('catalogFromSessionState', null, [
        {
          id: 'model_select',
          name: 'Model',
          category: 'model',
          type: 'select',
          currentValue: 'opus',
          options: [
            {
              group: 'flagship',
              name: 'Flagship',
              options: [{ value: 'opus', name: 'Opus', description: 'Top tier' }]
            },
            { value: 'sonnet', name: 'Sonnet' }
          ]
        }
      ]),
      read('catalogFromPersisted', {
        models: null,
        modelOption: {
          id: 'model',
          name: 'Model',
          currentValue: 'sonnet',
          options: [{ value: 'sonnet', name: 'Sonnet', description: null }]
        },
        updatedAt: 100
      }),
      read('catalogFromPersisted', null),
      read('isContextOption', contextOption),
      read('isContextOption', effortOption),
      read('isContextOption', {
        id: 'context',
        name: 'Context',
        type: 'boolean',
        currentValue: true
      }),
      read('splitContextOption', [effortOption, contextOption, fastOption]),
      read('composerOptionControls', {
        models: {
          currentModelId: 'legacy-1',
          availableModels: [{ modelId: 'legacy-1', name: 'Legacy 1' }]
        },
        modes: {
          currentModeId: 'default',
          availableModes: [{ id: 'default', name: 'Default' }]
        },
        configOptions: [
          effortOption,
          fastOption,
          contextOption,
          {
            id: 'mode',
            name: 'Mode',
            category: 'mode',
            type: 'select',
            currentValue: 'default',
            options: [{ value: 'default', name: 'Default' }]
          },
          { id: 'web', name: 'Web search', type: 'boolean', currentValue: true }
        ]
      }),
      read('effortGrid', 1),
      read('effortGrid', 3),
      read('effortGrid', 4),
      read('effortGrid', 5),
      read('effortGrid', 6)
    ]
  },
  {
    name: 'agent_tabs_groups_and_capacity',
    steps: [
      read('armableConfigId', claudeEntry, [claudeCfg, codexCfg]),
      read('armableConfigId', geminiEntry, [claudeCfg, codexCfg]),
      read('entryDisableReason', claudeEntry),
      read('entryDisableReason', cursorEntry),
      read('entryDisableReason', runtimeEntry),
      read('entryDisableReason', manualEntry),
      read('entryDisableReason', unavailEntry),
      read(
        'agentTabSelected',
        { configId: 'acp-registry:opencode', name: 'OpenCode', config: null, entry: openCodeEntry },
        'acp-registry:opencode-v2'
      ),
      read(
        'agentTabSelected',
        {
          configId: 'opencode',
          name: 'Custom OC',
          config: cfg('opencode', 'Custom OC'),
          entry: null
        },
        'acp-registry:opencode-v2'
      ),
      read(
        'agentTabViewId',
        { configId: 'acp-registry:opencode', name: 'OpenCode', config: null, entry: openCodeEntry },
        'acp-registry:opencode-v2'
      ),
      read('isInstalledTab', {
        configId: 'acp-registry:cursor',
        name: 'Cursor',
        config: null,
        entry: cursorEntry
      }),
      read(
        'agentGroup',
        {
          configId: 'acp-registry:gemini',
          name: 'Gemini CLI',
          config: geminiEntry.config,
          entry: geminiEntry
        },
        [claudeCfg],
        'acp-registry:claude-acp'
      ),
      read(
        'agentGroup',
        {
          configId: 'acp-registry:gemini',
          name: 'Gemini CLI',
          config: geminiEntry.config,
          entry: geminiEntry
        },
        [claudeCfg],
        'acp-registry:gemini'
      ),
      read('stableAgentTabs', {
        currentConfigId: 'acp-registry:codex-acp',
        armedConfigId: null,
        viewConfigId: null,
        entries: [codexEntry, claudeEntry, geminiEntry, cursorEntry],
        agentConfigs: [claudeCfg, codexCfg],
        capacity: 4
      }),
      read('buildAgentTabs', {
        currentConfigId: 'acp-registry:codex-acp',
        armedConfigId: 'acp-registry:claude-acp',
        viewConfigId: 'acp-registry:cursor',
        entries: [codexEntry, claudeEntry, geminiEntry, cursorEntry],
        agentConfigs: [claudeCfg, codexCfg, openCodeLegacyCfg],
        max: 3
      }),
      read('orderAndSplit', {
        tabs: [
          { configId: 'acp-registry:cursor', name: 'Cursor', config: null, entry: cursorEntry },
          {
            configId: 'acp-registry:codex-acp',
            name: 'Codex',
            config: codexCfg,
            entry: codexEntry
          },
          {
            configId: 'acp-registry:gemini',
            name: 'Gemini CLI',
            config: geminiEntry.config,
            entry: geminiEntry
          },
          {
            configId: 'acp-registry:claude-acp',
            name: 'Claude Code',
            config: claudeCfg,
            entry: claudeEntry
          }
        ],
        configs: [claudeCfg, codexCfg],
        currentConfigId: 'acp-registry:claude-acp',
        capacity: 3
      }),
      // localeCompare(…, { sensitivity: 'base' }): accents and case sort with their base letter.
      read('orderAndSplit', {
        tabs: BASE_SORT_NAMES.map((name, i) => {
          const c = cfg(`custom:${i}`, name)
          return { configId: c.id, name, config: c, entry: null }
        }),
        configs: BASE_SORT_NAMES.map((name, i) => cfg(`custom:${i}`, name)),
        currentConfigId: null,
        capacity: 40
      }),
      read('tabTrackCapacity', 300, 36, 8),
      read('tabTrackCapacity', 20, 36, 8),
      read('agentTrackCapacity', { rail: 'top', touch: false, width: null }),
      read('agentTrackCapacity', { rail: 'top', touch: true, width: null }),
      read('agentTrackCapacity', { rail: 'top', touch: true, width: 390 }),
      read('agentTrackCapacity', { rail: 'left', touch: false, width: null }),
      read(
        'modelMatches',
        { value: 'claude-opus-4-6', name: 'Opus 4.6', description: 'Deep reasoning' },
        'reason'
      ),
      read(
        'modelMatches',
        { value: 'claude-opus-4-6', name: 'Opus 4.6', description: 'Deep reasoning' },
        'gpt'
      )
    ]
  },
  {
    name: 'favorites_and_setup_phase',
    steps: [
      read('optionsSignature', undefined),
      read('optionsSignature', {}),
      read('optionsSignature', { z: '1', a: '2' }),
      read('favoriteKey', 'acp-registry:claude-acp', 'opus', {}),
      read('favoriteKey', 'acp-registry:claude-acp', 'opus', { effort: 'high' }),
      read('favoritePath', { configId: 'acp-registry:claude-acp', modelId: 'opus' }),
      read('favoritePath', {
        configId: 'acp-registry:claude-acp',
        modelId: 'opus',
        options: { b: '2', a: '1' }
      }),
      read('favoriteId', {
        configId: 'acp-registry:claude-acp',
        modelId: 'opus',
        options: { b: '2', a: '1' }
      }),
      read(
        'sameFavorite',
        { configId: 'c', modelId: 'm', options: { b: '2', a: '1' } },
        { configId: 'c', modelId: 'm', options: { a: '1', b: '2' } }
      ),
      read(
        'parseFavorites',
        JSON.stringify([
          { configId: 'c', modelId: 'm1', addedAt: '2026-01-01T00:00:00Z' },
          { configId: 'c', modelId: 'm1', addedAt: '2026-01-02T00:00:00Z' },
          { configId: '', modelId: 'bad', addedAt: '2026-01-01T00:00:00Z' },
          {
            configId: 'c',
            modelId: 'm2',
            options: { effort: 'high' },
            addedAt: '2026-01-01T00:00:00Z'
          },
          { configId: 'c', modelId: 'badopt', options: { x: 42 }, addedAt: '2026-01-01T00:00:00Z' }
        ])
      ),
      read('parseFavorites', 'not json'),
      read('snapshotEffortLabel', { reasoning_effort: 'high' }, [effortOption]),
      read('snapshotEffortLabel', { thinking_budget: 'medium' }, []),
      read('snapshotEffortLabel', { thinking_budget: 'true' }, []),
      read('resolveFavorites', {
        favorites: [
          {
            configId: 'acp-registry:claude-acp',
            modelId: 'opus',
            options: { reasoning_effort: 'high', fast_mode: 'off' },
            addedAt: '2026-01-01T00:00:00Z'
          },
          {
            configId: 'acp-registry:claude-acp',
            modelId: 'opus',
            options: { reasoning_effort: 'high', fast_mode: 'on' },
            addedAt: '2026-01-02T00:00:00Z'
          },
          {
            configId: 'acp-registry:cursor',
            modelId: 'auto',
            addedAt: '2026-01-03T00:00:00Z'
          }
        ],
        catalogs: {
          'acp-registry:claude-acp': {
            id: 'model',
            source: 'config',
            options: [{ value: 'opus', name: 'Opus', description: null }],
            currentValue: 'opus'
          },
          'acp-registry:cursor': {
            id: 'model',
            source: 'config',
            options: [{ value: 'auto', name: 'Auto', description: null }],
            currentValue: 'auto'
          }
        },
        installedIds: ['acp-registry:claude-acp'],
        optionsByConfig: {
          'acp-registry:claude-acp': [effortOption, fastOption]
        }
      }),
      read('snapshotMatches', { effort: 'high' }, { effort: 'high', fast: 'off' }),
      read('snapshotMatches', { effort: 'high' }, { effort: 'low' }),
      read('snapshotMatches', { effort: 'high' }, {}),
      read('setupPhase', {
        stored: false,
        save: { kind: 'idle' },
        modelsKnown: false,
        prepareError: null
      }),
      read('setupPhase', {
        stored: false,
        save: { kind: 'saving' },
        modelsKnown: false,
        prepareError: null
      }),
      read('setupPhase', {
        stored: false,
        save: { kind: 'failed', message: 'disk full' },
        modelsKnown: false,
        prepareError: null
      }),
      read('setupPhase', {
        stored: true,
        save: { kind: 'idle' },
        modelsKnown: false,
        prepareError: null
      }),
      read('setupPhase', {
        stored: true,
        save: { kind: 'idle' },
        modelsKnown: true,
        prepareError: null
      }),
      read('setupPhase', {
        stored: true,
        save: { kind: 'idle' },
        modelsKnown: false,
        prepareError: {
          category: 'auth',
          label: 'Sign in required',
          detail: 'Run login',
          definite: true
        }
      }),
      read('setupPhase', {
        stored: true,
        save: { kind: 'idle' },
        modelsKnown: false,
        prepareError: {
          category: 'spawn',
          label: 'Not found',
          detail: 'Missing binary',
          definite: true
        }
      })
    ]
  }
]
