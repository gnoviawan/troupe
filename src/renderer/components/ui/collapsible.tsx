import { Slot } from '@radix-ui/react-slot'
import * as React from 'react'

/*
 * Collapsible with the Radix Collapsible API, attributes and ARIA wiring
 * (`aria-controls`, `aria-expanded`, `data-state`, `data-disabled`), minus the
 * measuring. Radix's content measures itself with getBoundingClientRect in a
 * layout effect on every mount and toggle, after writing inline styles, so it
 * can publish `--radix-collapsible-content-height`. Nothing here reads that
 * variable (the chat rows animate with CollapseExpandMotion), and a chat that
 * opens mounts dozens of these rows: each mount forced a style and layout pass
 * in the middle of the commit.
 *
 * Content without `forceMount` renders only while open (no exit animation
 * keeps it mounted; no consumer has one). With `forceMount` it always renders,
 * as Radix's does.
 */

interface CollapsibleContextValue {
  open: boolean
  disabled: boolean
  contentId: string
  toggle: () => void
}

const CollapsibleContext = React.createContext<CollapsibleContextValue | null>(null)

function useCollapsibleContext(part: string): CollapsibleContextValue {
  const context = React.useContext(CollapsibleContext)
  if (!context) throw new Error(`${part} must be used within <Collapsible>`)
  return context
}

function stateOf(open: boolean): 'open' | 'closed' {
  return open ? 'open' : 'closed'
}

type CollapsibleProps = React.ComponentPropsWithoutRef<'div'> & {
  open?: boolean
  defaultOpen?: boolean
  onOpenChange?: (open: boolean) => void
  disabled?: boolean
}

const Collapsible = React.forwardRef<HTMLDivElement, CollapsibleProps>(function Collapsible(
  { open: openProp, defaultOpen = false, onOpenChange, disabled = false, ...props },
  ref
) {
  const [uncontrolledOpen, setUncontrolledOpen] = React.useState(defaultOpen)
  const controlled = openProp !== undefined
  const open = controlled ? openProp : uncontrolledOpen
  const contentId = React.useId()
  // The committed values, so `toggle` stays one function for the root's
  // lifetime and never reads a render React discarded.
  const latest = React.useRef({ open, controlled, onOpenChange })
  React.useLayoutEffect(() => {
    latest.current = { open, controlled, onOpenChange }
  })
  const toggle = React.useCallback(() => {
    const { open: current, controlled: isControlled, onOpenChange: notify } = latest.current
    if (!isControlled) setUncontrolledOpen(!current)
    notify?.(!current)
  }, [])
  const value = React.useMemo(
    () => ({ open, disabled, contentId, toggle }),
    [open, disabled, contentId, toggle]
  )
  return (
    <CollapsibleContext.Provider value={value}>
      <div
        data-state={stateOf(open)}
        data-disabled={disabled ? '' : undefined}
        {...props}
        ref={ref}
      />
    </CollapsibleContext.Provider>
  )
})

type CollapsibleTriggerProps = React.ComponentPropsWithoutRef<'button'> & { asChild?: boolean }

const CollapsibleTrigger = React.forwardRef<HTMLButtonElement, CollapsibleTriggerProps>(
  function CollapsibleTrigger({ asChild = false, onClick, ...props }, ref) {
    const context = useCollapsibleContext('CollapsibleTrigger')
    const Component = asChild ? Slot : 'button'
    return (
      <Component
        type="button"
        aria-controls={context.contentId}
        aria-expanded={context.open}
        data-state={stateOf(context.open)}
        data-disabled={context.disabled ? '' : undefined}
        disabled={context.disabled}
        {...props}
        ref={ref}
        onClick={(event: React.MouseEvent<HTMLButtonElement>) => {
          onClick?.(event)
          if (!event.defaultPrevented) context.toggle()
        }}
      />
    )
  }
)

type CollapsibleContentProps = React.ComponentPropsWithoutRef<'div'> & { forceMount?: true }

const CollapsibleContent = React.forwardRef<HTMLDivElement, CollapsibleContentProps>(
  function CollapsibleContent({ forceMount, ...props }, ref) {
    const context = useCollapsibleContext('CollapsibleContent')
    if (!forceMount && !context.open) return null
    return (
      <div
        data-state={stateOf(context.open)}
        data-disabled={context.disabled ? '' : undefined}
        id={context.contentId}
        {...props}
        ref={ref}
      />
    )
  }
)

export { Collapsible, CollapsibleContent, CollapsibleTrigger }
