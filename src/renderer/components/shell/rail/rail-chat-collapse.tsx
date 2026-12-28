import { cn } from '@/lib/utils'

/**
 * Collapses or expands the chat list under the project row. The grid row
 * goes 0fr ↔ 1fr (the rows below follow it), and the chats fade with a 4px
 * lift: 200ms open, 150ms close, on the strong ease-out. Transitions, so a
 * quick second toggle reverses from where it is. Nothing moves on first
 * paint, and nothing moves with reduced motion. A closed list is `inert`.
 */
export function RailChatCollapse({
  hidden,
  children
}: {
  hidden: boolean
  children: React.ReactNode
}): React.JSX.Element {
  return (
    <div
      data-rail-chats-collapse={hidden ? 'closed' : 'open'}
      // React 18 has no boolean `inert`; an empty string sets the attribute.
      {...(hidden ? { inert: '' } : {})}
      className={cn(
        'grid transition-[grid-template-rows] ease-[cubic-bezier(0.23,1,0.32,1)] motion-reduce:transition-none',
        hidden ? 'grid-rows-[0fr] duration-150' : 'grid-rows-[1fr] duration-200'
      )}
    >
      <div className="min-h-0 overflow-hidden">
        <div
          className={cn(
            'transition-[opacity,translate] ease-[cubic-bezier(0.23,1,0.32,1)] motion-reduce:transition-none',
            hidden
              ? '-translate-y-1 opacity-0 duration-150'
              : 'translate-y-0 opacity-100 duration-200'
          )}
        >
          {children}
        </div>
      </div>
    </div>
  )
}
