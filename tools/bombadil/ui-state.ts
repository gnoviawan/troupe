/**
 * Normalized UI state contract shared by Bombadil exploration (Q2),
 * state-graph diffing (Q4), and differential replay (Q5).
 *
 * Keep this module pure and browser-safe (no Node/Bun-only imports):
 * Bombadil bundles `troupe.bombadil.ts` into the browser runtime.
 */

export type UiClient = 'react' | 'rune'

export type UiControlState = {
  selected: boolean
  expanded: boolean | null
  checked: boolean | null
  disabled: boolean
}

export type UiControl = {
  role: string
  name: string
  state: UiControlState
}

export type UiState = {
  client: UiClient
  route: string
  dialog: string | null
  controls: UiControl[]
  focus: string | null
}

/** Deterministic comparator for sorting controls by `(role, name)`. */
export function compareControls(
  a: Pick<UiControl, 'role' | 'name'>,
  b: Pick<UiControl, 'role' | 'name'>
): number {
  if (a.role !== b.role) return a.role < b.role ? -1 : 1
  if (a.name !== b.name) return a.name < b.name ? -1 : 1
  return 0
}

const FNV_OFFSET_BASIS = 0xcbf29ce484222325n
const FNV_PRIME = 0x100000001b3n
const MASK_64 = 0xffffffffffffffffn

function fnv1a64Hex(input: string): string {
  const bytes = new TextEncoder().encode(input)
  let hash = FNV_OFFSET_BASIS
  for (let i = 0; i < bytes.length; i++) {
    hash ^= BigInt(bytes[i]!)
    hash = (hash * FNV_PRIME) & MASK_64
  }
  return hash.toString(16).padStart(16, '0')
}

/**
 * Hash a `UiState`'s route, open dialog name, and sorted `(role, name)` pairs.
 * Deliberately ignores `client`, `focus`, and control `state` flags so matching
 * screens across React and Rune produce one shared fingerprint once normalized.
 */
export function fingerprint(state: Pick<UiState, 'route' | 'dialog' | 'controls'>): string {
  const pairs = state.controls
    .map((c) => [c.role, c.name] as [string, string])
    .sort((a, b) => {
      if (a[0] !== b[0]) return a[0] < b[0] ? -1 : 1
      if (a[1] !== b[1]) return a[1] < b[1] ? -1 : 1
      return 0
    })
  return fnv1a64Hex(JSON.stringify([state.route, state.dialog, pairs]))
}

function isBooleanOrNull(value: unknown): value is boolean | null {
  return value === null || typeof value === 'boolean'
}

export function isUiControlState(value: unknown): value is UiControlState {
  if (typeof value !== 'object' || value === null) return false
  const v = value as Record<string, unknown>
  return (
    typeof v.selected === 'boolean' &&
    isBooleanOrNull(v.expanded) &&
    isBooleanOrNull(v.checked) &&
    typeof v.disabled === 'boolean'
  )
}

export function isUiControl(value: unknown): value is UiControl {
  if (typeof value !== 'object' || value === null) return false
  const v = value as Record<string, unknown>
  return typeof v.role === 'string' && typeof v.name === 'string' && isUiControlState(v.state)
}

/** Runtime type guard for `UiState` (used by `states.ts` and tests). */
export function isUiState(value: unknown): value is UiState {
  if (typeof value !== 'object' || value === null) return false
  const v = value as Record<string, unknown>
  return (
    (v.client === 'react' || v.client === 'rune') &&
    typeof v.route === 'string' &&
    (v.dialog === null || typeof v.dialog === 'string') &&
    Array.isArray(v.controls) &&
    v.controls.every(isUiControl) &&
    (v.focus === null || typeof v.focus === 'string')
  )
}
