/**
 * Pure helpers for the slash-command menu. Kept free of React/store so they can
 * be unit-tested directly. The menu aggregates three ACP sources into ordered
 * sections and honors the "config options supersede modes" precedence
 * (ADR-003.4).
 */
import { defaultFilter } from 'cmdk'
import type {
  AvailableCommand,
  SessionConfigOption,
  SessionMode,
  SessionModeState
} from '@/lib/acp-api'
import { isComposerTriggerBoundary } from '@/lib/skill-tokens'
import type { AgentSkillSummary } from '@/lib/skills-api'
import {
  dropDuplicateSingletonConfigOptions,
  flattenConfigOptionValues
} from './chat-input-bar-config'

export interface SlashCommandItem {
  kind: 'command'
  name: string
  description: string | null
  hint: string | null
}

export interface SlashConfigItem {
  kind: 'config'
  configId: string
  valueId: string
  label: string
  description: string | null
  selected: boolean
}

export interface SlashModeItem {
  kind: 'mode'
  modeId: string
  label: string
  description: string | null
  selected: boolean
}

export interface SlashSkillItem {
  kind: 'skill'
  name: string
  description: string | null
  scope: string
  /** Absolute `SKILL.md` path, captured at pick time so the composer can record
   * it for the wire prompt without an IPC read at send. */
  path: string
}

export type SlashItem = SlashCommandItem | SlashConfigItem | SlashModeItem | SlashSkillItem

export interface SlashSection {
  /** Stable key for the section. */
  id: string
  /** Human-readable heading. */
  heading: string
  items: SlashItem[]
}

export interface SlashMenuInput {
  commands: AvailableCommand[]
  configOptions: SessionConfigOption[]
  modes: SessionModeState | null
  skills?: AgentSkillSummary[]
  /** The text after the leading `/`, used to filter. */
  filter: string
}

interface MatchFields {
  names: (string | null | undefined)[]
  details: (string | null | undefined)[]
}

/**
 * Rank one menu row against the filter. `null` drops the row. A fuzzy hit on a
 * name scores above 0 (cmdk's command-score, as in the command palette). A
 * plain substring hit on a description scores 0, below every name hit. An
 * empty filter keeps every row at 0, so the original order stands.
 */
function scoreFields(filter: string, { names, details }: MatchFields): number | null {
  if (!filter) return 0
  const nameScore = Math.max(0, ...names.map((name) => (name ? defaultFilter(name, filter) : 0)))
  if (nameScore > 0) return nameScore
  const lower = filter.toLowerCase()
  return details.some((detail) => (detail ?? '').toLowerCase().includes(lower)) ? 0 : null
}

interface ScoredItem {
  item: SlashItem
  score: number
}

interface ScoredSection {
  section: SlashSection
  best: number
}

function scoreEntries<T>(
  entries: readonly T[],
  filter: string,
  fields: (entry: T) => MatchFields,
  toItem: (entry: T) => SlashItem
): ScoredItem[] {
  return entries.flatMap((entry) => {
    const score = scoreFields(filter, fields(entry))
    return score === null ? [] : [{ item: toItem(entry), score }]
  })
}

function pushSection(
  out: ScoredSection[],
  id: string,
  heading: string,
  scored: ScoredItem[]
): void {
  if (scored.length === 0) return
  scored.sort((a, b) => b.score - a.score)
  out.push({ section: { id, heading, items: scored.map((s) => s.item) }, best: scored[0].score })
}

export const KNOWN_CATEGORY_HEADINGS: Record<string, string> = {
  mode: 'Mode',
  model: 'Model',
  thought_level: 'Thinking Level'
}

function headingForCategory(category: string | null | undefined, fallbackName: string): string {
  if (category && KNOWN_CATEGORY_HEADINGS[category]) return KNOWN_CATEGORY_HEADINGS[category]
  // Unknown/custom categories: use the option's own name as the heading.
  return fallbackName
}

/** Prefix some harnesses use when they publish a discovered skill as a
 * command (`skill:<name>`, e.g. Devin). */
const PROMOTED_SKILL_COMMAND_PREFIX = 'skill:'

/** Strip the agent skill-promotion prefix, if present. Case-insensitive on
 * the prefix (agent command names are unconstrained); the suffix is trimmed
 * and lowercased for comparison against skill names. */
function promotedSkillName(name: string): string | null {
  if (!name.toLowerCase().startsWith(PROMOTED_SKILL_COMMAND_PREFIX)) return null
  const suffix = name.slice(PROMOTED_SKILL_COMMAND_PREFIX.length).trim().toLowerCase()
  return suffix || null
}

function skillKey(name: string): string {
  return name.trim().toLowerCase()
}

/** True when this ACP command names an installed skill. A bare name and a
 * `skill:<name>` suffix both count. Comparison is case-insensitive. */
function commandNamesInstalledSkill(commandName: string, skillNames: Set<string>): boolean {
  const bare = skillKey(commandName)
  if (bare && skillNames.has(bare)) return true
  const promoted = promotedSkillName(commandName)
  return promoted !== null && skillNames.has(promoted)
}

/**
 * Build ordered menu sections from the active session's ACP state.
 *
 * Unfiltered order: Skills, then Commands, then each config option as its own
 * section (preserving the agent's array order). When `configOptions` is
 * non-empty, the legacy `modes` section is omitted entirely (precedence).
 * When it is empty, a single legacy Modes section is emitted if modes exist.
 *
 * A filter ranks items within each section by score, then sections by their
 * best item, both stable. Otherwise a section of weak fuzzy hits would sit
 * above a section holding the exact match, and take the highlight.
 */
export function buildSlashSections(input: SlashMenuInput): SlashSection[] {
  const { commands, configOptions, modes, skills = [] } = input
  const filter = input.filter.trim()
  const sections: ScoredSection[] = []

  // First-wins dedupe for promoted singleton categories (#444): a duplicate
  // `thought_level`/`model` option must not emit a second "Thinking Level"/
  // "Model" section next to the promoted chip's section.
  const dedupedConfigOptions = dropDuplicateSingletonConfigOptions(configOptions)

  // The text filter runs after the skill/command dedupe. An installed skill
  // hides its harness command even when the current filter hides the skill
  // row, so the same skill cannot come back as a command.
  const installedSkillNames = new Set(
    skills.map((skill) => skillKey(skill.name)).filter((name) => name.length > 0)
  )
  pushSection(
    sections,
    'skills',
    'Skills',
    scoreEntries(
      skills,
      filter,
      (s) => ({ names: [s.name], details: [s.description] }),
      (s) => ({
        kind: 'skill',
        name: s.name,
        description: s.description || null,
        scope: s.scope,
        path: s.path
      })
    )
  )

  // Disk skills are the skill rows. Hide a harness command that repeats one:
  // the same name, or a re-promotion `skill:<name>`. A `skill:` command whose
  // suffix termul did not discover stays listed.
  pushSection(
    sections,
    'commands',
    'Commands',
    scoreEntries(
      commands.filter((c) => !commandNamesInstalledSkill(c.name, installedSkillNames)),
      filter,
      (c) => ({ names: [c.name], details: [c.description] }),
      (c) => ({
        kind: 'command',
        name: c.name,
        description: c.description ?? null,
        hint: c.input?.hint?.trim() || null
      })
    )
  )

  if (dedupedConfigOptions.length > 0) {
    for (const option of dedupedConfigOptions) {
      pushSection(
        sections,
        `config:${option.id}`,
        headingForCategory(option.category, option.name),
        scoreEntries(
          flattenConfigOptionValues(option),
          filter,
          (v) => ({ names: [v.name, option.name], details: [v.description] }),
          (v) => ({
            kind: 'config',
            configId: option.id,
            valueId: v.value ?? '',
            label: v.name,
            description: v.description ?? null,
            selected: v.value === option.currentValue
          })
        )
      )
    }
  } else if (modes && modes.availableModes.length > 0) {
    pushSection(
      sections,
      'modes',
      'Mode',
      scoreEntries(
        modes.availableModes,
        filter,
        (m: SessionMode) => ({ names: [m.name], details: [m.description] }),
        (m: SessionMode) => ({
          kind: 'mode',
          modeId: m.id,
          label: m.name,
          description: m.description ?? null,
          selected: m.id === modes.currentModeId
        })
      )
    )
  }

  sections.sort((a, b) => b.best - a.best)
  return sections.map((s) => s.section)
}

/** True when the input value is a lone leading slash-token (opens the menu). */
export function isSlashTrigger(value: string): boolean {
  return /^\/\S*$/.test(value)
}

/** Result of detecting a slash trigger token at any position in the input. */
export interface SlashTriggerMatch {
  /** Start index of the `/` character. */
  start: number
  /** End index (exclusive) of the trigger token. */
  end: number
  /** The text after the leading `/` (empty string for a lone `/`). */
  filter: string
}

/**
 * Detect the slash token that contains the caret.
 *
 * The token is a `/` plus the following non-space characters. The character
 * before that `/` is the start of the text, a space, or a line break. Text
 * after the token does not hide the menu. A `/` inside a word does not match.
 * When `caret` is omitted, the caret is the end of `value`.
 */
export function findSlashTrigger(
  value: string,
  caret: number = value.length
): SlashTriggerMatch | null {
  if (caret <= 0 || caret > value.length) return null
  const previous = value[caret - 1]
  if (previous === undefined || /\s/.test(previous)) return null
  let start = caret - 1
  while (start > 0 && !isComposerTriggerBoundary(value, start)) start -= 1
  if (value[start] !== '/') return null
  if (caret <= start) return null
  return { start, end: caret, filter: value.slice(start + 1, caret) }
}

/** Extract the filter text from the slash token at the caret. */
export function slashFilter(value: string, caret?: number): string {
  return findSlashTrigger(value, caret)?.filter ?? ''
}

/** True when the caret sits in a slash token. */
export function isSlashTriggerAny(value: string, caret?: number): boolean {
  return findSlashTrigger(value, caret) !== null
}

/** Replace a leading `/token` with `/<name> ` when a command is chosen. */
export function applyCommandToInput(value: string, commandName: string): string {
  if (isSlashTrigger(value)) {
    return `/${commandName} `
  }
  // Defensive: if somehow not a trigger, append.
  return `${value}/${commandName} `
}
