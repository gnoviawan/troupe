import {
  TooltipContent as SdkTooltipContentPart,
  Tooltip as SdkTooltipRoot,
  TooltipTrigger as SdkTooltipTriggerPart
} from '@ui-sdk/react/tooltip'
import type * as React from 'react'

import { cn } from '@/lib/utils'

/**
 * Tooltip built on UI SDK (`@ui-sdk/react`, ui-sdk.dev), the
 * one wrapper renderer code imports it through. It looks and moves like
 * `ui/tooltip` (Radix): the same surface, the 80ms appear delay, 150ms
 * fade + scale(0.98→1) in, 50ms out, and no motion under reduced motion
 * (`.sdk-tooltip-content` in index.css). New components use this one; the
 * Radix tooltips are not migrated.
 *
 * Compose it as `SdkTooltip > SdkTooltipTrigger + SdkTooltipContent`. Pass
 * the trigger element through `render` to keep its own element, classes and
 * handlers: `<SdkTooltipTrigger render={<button … />} />`.
 *
 * React 18: UI SDK lists React 19 as its peer and passes refs as props, which
 * React 18 does not. A `ref` on the `render` element is therefore not
 * forwarded (do not rely on one), and React logs a one-time dev warning
 * ("`ref` is not a prop"). Both go away with React 19. `sdk-tooltip.test.tsx`
 * pins what works.
 */
export function SdkTooltip({
  delay = 80,
  ...props
}: React.ComponentProps<typeof SdkTooltipRoot>): React.JSX.Element {
  return <SdkTooltipRoot delay={delay} {...props} />
}

export const SdkTooltipTrigger = SdkTooltipTriggerPart

/** The tooltip surface. `side` and `sideOffset` (4px) position it against the trigger. */
export function SdkTooltipContent({
  className,
  sideOffset = 4,
  ...props
}: React.ComponentProps<typeof SdkTooltipContentPart>): React.JSX.Element | null {
  return (
    <SdkTooltipContentPart
      sideOffset={sideOffset}
      className={cn(
        'sdk-tooltip-content z-50 rounded-lg border bg-popover px-3 py-1.5 text-sm text-popover-foreground shadow-md',
        className
      )}
      {...props}
    />
  )
}
