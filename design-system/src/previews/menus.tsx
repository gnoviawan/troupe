import { useState } from 'react'
import { Copy, Edit, FolderOpen, Terminal, Trash2 } from '@/components/icons'
import { AnimatedMenuContent } from '@/components/ui/animated-menu-content'
import { Button } from '@/components/ui/button'
import {
  Command,
  CommandDialog,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
  CommandSeparator
} from '@/components/ui/command'
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuLabel,
  ContextMenuSeparator,
  ContextMenuShortcut,
  ContextMenuTrigger
} from '@/components/ui/context-menu'
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuShortcut,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger
} from '@/components/ui/dropdown-menu'
import { Kbd } from '@/components/ui/kbd'
import { MENU_ITEM_CLASS, MENU_LABEL_CLASS, MENU_SHORTCUT_CLASS } from '@/components/ui/menu-styles'
import { Popover, PopoverTrigger } from '@/components/ui/popover'
import { Caption, Pad, Row } from './kit'
import { MOCK_COMMANDS } from './mocks'

/* ------------------------------------------------------------------ Menus */

export function DropdownMenuPreview() {
  const [wrap, setWrap] = useState(true)
  const [minimap, setMinimap] = useState(false)
  const [shell, setShell] = useState('zsh')
  return (
    <Pad className="gap-4">
      <Row label="Dropdown">
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="outline">View options</Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start" className="w-56">
            <DropdownMenuLabel>Editor</DropdownMenuLabel>
            <DropdownMenuCheckboxItem checked={wrap} onCheckedChange={setWrap}>
              Word wrap
            </DropdownMenuCheckboxItem>
            <DropdownMenuCheckboxItem checked={minimap} onCheckedChange={setMinimap}>
              Minimap
            </DropdownMenuCheckboxItem>
            <DropdownMenuSeparator />
            <DropdownMenuLabel>Default shell</DropdownMenuLabel>
            <DropdownMenuRadioGroup value={shell} onValueChange={setShell}>
              {['bash', 'zsh', 'fish'].map((value) => (
                <DropdownMenuRadioItem key={value} value={value}>
                  {value}
                </DropdownMenuRadioItem>
              ))}
            </DropdownMenuRadioGroup>
            <DropdownMenuSeparator />
            <DropdownMenuSub>
              <DropdownMenuSubTrigger>Open in</DropdownMenuSubTrigger>
              <DropdownMenuSubContent>
                <DropdownMenuItem>New tab</DropdownMenuItem>
                <DropdownMenuItem>Split right</DropdownMenuItem>
              </DropdownMenuSubContent>
            </DropdownMenuSub>
            <DropdownMenuItem>
              New terminal
              <DropdownMenuShortcut>Ctrl+T</DropdownMenuShortcut>
            </DropdownMenuItem>
            <DropdownMenuItem disabled>Disabled item</DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </Row>
      <Row label="Context">
        <ContextMenu>
          <ContextMenuTrigger className="flex h-20 w-64 items-center justify-center rounded-lg border border-dashed border-border text-xs text-muted-foreground">
            Right-click here
          </ContextMenuTrigger>
          <ContextMenuContent className="w-52">
            <ContextMenuLabel>src/server/index.ts</ContextMenuLabel>
            <ContextMenuItem>
              <FolderOpen aria-hidden />
              Reveal in explorer
            </ContextMenuItem>
            <ContextMenuItem>
              <Copy aria-hidden />
              Copy path
              <ContextMenuShortcut>Ctrl+Shift+C</ContextMenuShortcut>
            </ContextMenuItem>
            <ContextMenuItem>
              <Edit aria-hidden />
              Rename
            </ContextMenuItem>
            <ContextMenuSeparator />
            <ContextMenuItem variant="destructive">
              <Trash2 aria-hidden />
              Delete
            </ContextMenuItem>
          </ContextMenuContent>
        </ContextMenu>
      </Row>
    </Pad>
  )
}

function CommandItems() {
  const groups = [...new Set(MOCK_COMMANDS.map((command) => command.group))]
  return (
    <>
      <CommandEmpty>No commands found.</CommandEmpty>
      {groups.map((group, index) => (
        <div key={group}>
          {index > 0 ? <CommandSeparator /> : null}
          <CommandGroup heading={group}>
            {MOCK_COMMANDS.filter((command) => command.group === group).map((command) => (
              <CommandItem key={command.label} value={command.label}>
                <Terminal aria-hidden />
                <span>{command.label}</span>
                <Kbd keys={command.shortcut} className="ml-auto" />
              </CommandItem>
            ))}
          </CommandGroup>
        </div>
      ))}
    </>
  )
}

export function CommandPreview() {
  const [open, setOpen] = useState(false)
  return (
    <Pad className="gap-4">
      <Command className="rounded-xl border border-border">
        <CommandInput placeholder="Type a command" />
        <CommandList className="max-h-56">
          <CommandItems />
        </CommandList>
      </Command>
      <Row label="dialog">
        <Button variant="outline" onClick={() => setOpen(true)}>
          Open CommandDialog
        </Button>
      </Row>
      <CommandDialog open={open} onOpenChange={setOpen}>
        <CommandInput placeholder="Type a command" />
        <CommandList>
          <CommandItems />
        </CommandList>
      </CommandDialog>
    </Pad>
  )
}
/* ------------------------------------------------------ Animated popover */

const SURFACES = ['menu', 'panel'] as const

function AnimatedMenuDemo({ surface }: { surface: (typeof SURFACES)[number] }) {
  const [open, setOpen] = useState(false)
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button variant="outline">{surface === 'menu' ? 'Sort chats' : 'Project card'}</Button>
      </PopoverTrigger>
      <AnimatedMenuContent open={open} align="start" surface={surface} className="w-52 p-1">
        <div className={MENU_LABEL_CLASS}>Sort by</div>
        {[
          ['Last activity', 'Ctrl+1'],
          ['Name', 'Ctrl+2'],
          ['Created', '']
        ].map(([label, shortcut]) => (
          <button
            key={label}
            type="button"
            className={`${MENU_ITEM_CLASS} w-full hover:bg-foreground/[0.06]`}
            onClick={() => setOpen(false)}
          >
            {label}
            {shortcut ? <span className={MENU_SHORTCUT_CLASS}>{shortcut}</span> : null}
          </button>
        ))}
      </AnimatedMenuContent>
    </Popover>
  )
}

export function AnimatedMenuPreview() {
  return (
    <Pad className="gap-4">
      <Row label="surface">
        {SURFACES.map((surface) => (
          <AnimatedMenuDemo key={surface} surface={surface} />
        ))}
      </Row>
      <Caption>
        Popover with the shared menu motion: grows from the trigger, fades out, reverses if closed
        halfway. menu is the menu shell; panel is the V2 overlay panel.
      </Caption>
    </Pad>
  )
}
