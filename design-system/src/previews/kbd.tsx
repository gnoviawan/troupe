import { Kbd } from '@/components/ui/kbd'
import { MENU_ITEM_CLASS } from '@/components/ui/menu-styles'
import { cn } from '@/lib/utils'
import { Caption, Pad, Row } from './kit'

const COMBOS = [['mod', 'k'], 'mod+shift+p', ['alt', 'enter'], 'esc', ['up', 'down'], '/'] as const

/**
 * The key chip for each platform from one key list, both sizes and both
 * surfaces, and in the menu row it sits in most often.
 */
export function KbdPreview() {
  return (
    <Pad className="gap-4">
      <Row label="macOS" center>
        {COMBOS.map((keys) => (
          <Kbd key={String(keys)} keys={keys} platform="mac" />
        ))}
      </Row>
      <Row label="Windows" center>
        {COMBOS.map((keys) => (
          <Kbd key={String(keys)} keys={keys} platform="other" />
        ))}
      </Row>
      <Row label="md" center>
        <Kbd keys={['mod', 'k']} size="md" platform="mac" />
        <Kbd keys={['mod', 'k']} size="md" platform="other" />
      </Row>
      <Row label="keycap" center>
        <Kbd keys={['mod', 'k']} surface="keycap" platform="mac" />
        <Kbd keys={['mod', 'k']} surface="keycap" platform="other" />
      </Row>
      <Row label="in a menu" center>
        <div className="w-60 rounded-xl border bg-popover p-1">
          <div className={cn(MENU_ITEM_CLASS, 'bg-foreground/[0.06] text-foreground')}>
            Search chats
            <Kbd keys={['mod', 'k']} className="ml-auto" />
          </div>
          <div className={MENU_ITEM_CLASS}>
            Command palette
            <Kbd keys="mod+shift+p" className="ml-auto" />
          </div>
        </div>
      </Row>
      <Caption>
        One key list per shortcut: mod is ⌘ on a Mac and Ctrl elsewhere, found from the platform
        when it is not set. Screen readers hear the keys spelled out.
      </Caption>
    </Pad>
  )
}
