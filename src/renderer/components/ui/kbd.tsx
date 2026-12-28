import type * as React from 'react'
import { currentKbdPlatform, describeKbdKeys, type KbdPlatform } from '@/lib/kbd-keys'
import { cn } from '@/lib/utils'

export type { KbdPlatform } from '@/lib/kbd-keys'

/**
 * The chip itself: the control fill, a hairline edge and a 2px bottom lip, like
 * a key on the keyboard. `keycap` drops the edge for the raised `.keycap`
 * surface the Rail tooltips use.
 */
const SURFACE = {
  chip: 'border border-b-2 border-border bg-control-fill',
  keycap: 'keycap'
} as const

/** sm: 18px high (menus, hints, tooltips). md: 22px high (lists, help sheets). */
const SIZE = {
  sm: 'h-4.5 min-w-4.5 rounded-[5px] px-1.25',
  md: 'h-5.5 min-w-5.5 rounded-md px-1.5'
} as const

export interface KbdProps extends Omit<React.ComponentProps<'kbd'>, 'children'> {
  /**
   * One key or a combo, drawn for the platform: `'esc'`, `['mod', 'k']`,
   * `'mod+shift+p'`, or a label `formatKeyForDisplay` made (`'⇧⌘P'`). `mod`
   * is ⌘ on a Mac and Ctrl elsewhere; see `lib/kbd-keys.ts` for every name.
   */
  keys?: string | readonly string[]
  /** Shown as one plain key when `keys` is left out. */
  children?: React.ReactNode
  size?: keyof typeof SIZE
  surface?: keyof typeof SURFACE
  /** Draw the keys for a Mac (⌘ ⌥ ⇧ ↵) or for Windows and Linux (Ctrl, Alt, Shift, Enter). Detected when left out. */
  platform?: KbdPlatform
}

/**
 * Keyboard key chip. One chip holds a whole combo: "⌘K" close together on a
 * Mac, "Ctrl K" with a small space elsewhere. The glyphs are hidden from
 * screen readers, which hear the keys spelled out ("Command K").
 */
export function Kbd({
  keys,
  children,
  size = 'sm',
  surface = 'chip',
  platform,
  className,
  ...props
}: KbdProps): React.JSX.Element | null {
  const os = platform ?? currentKbdPlatform()
  const parts = keys === undefined ? [] : describeKbdKeys(keys, os)
  if (parts.length === 0 && (children === undefined || children === null || children === '')) {
    return null
  }
  // "Tab" reads as it is drawn: no hidden copy for the screen reader then.
  const plain = parts.length === 1 && parts[0]?.spoken === parts[0]?.label
  return (
    <kbd
      data-os={os}
      className={cn(
        'relative inline-flex shrink-0 select-none items-center justify-center whitespace-nowrap align-middle',
        'font-sans text-3xs font-medium leading-none tracking-[0.02em] text-muted-foreground tabular-nums',
        SURFACE[surface],
        SIZE[size],
        className
      )}
      {...props}
    >
      {plain ? (
        parts[0]?.label
      ) : parts.length > 0 ? (
        <>
          <span
            aria-hidden="true"
            className={cn(
              'inline-flex items-center [direction:ltr] [unicode-bidi:isolate]',
              os === 'mac' ? 'gap-px' : 'gap-0.75'
            )}
          >
            {parts.map((part, index) => (
              // A combo can repeat a key and never reorders, so its place is its key.
              <span key={index} className={part.glyph ? 'text-[1.1em]' : undefined}>
                {part.label}
              </span>
            ))}
          </span>
          <span className="sr-only">{parts.map((part) => part.spoken).join(' ')}</span>
        </>
      ) : (
        children
      )}
    </kbd>
  )
}
