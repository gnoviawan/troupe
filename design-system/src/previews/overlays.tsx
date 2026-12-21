import { useState } from 'react'
import { Cpu, Trash2, Zap } from '@/components/icons'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger
} from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger
} from '@/components/ui/dialog'
import { type GalleryImage, ImageGalleryLightbox } from '@/components/ui/image-gallery-lightbox'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  MobileSheetContent,
  SheetGroup,
  SheetIconWell,
  SheetRow,
  SheetSwitchRow,
  useSheetStack
} from '@/components/ui/mobile-sheet'
import {
  Sheet,
  SheetClose,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
  SheetTrigger
} from '@/components/ui/sheet'
import { toast } from '@/components/ui/sonner'
import { Caption, Pad, Row } from './kit'

/* --------------------------------------------------------- Dialog, Sheet */

export function DialogPreview() {
  return (
    <Pad className="gap-4">
      <Row label="Dialog">
        <Dialog>
          <DialogTrigger asChild>
            <Button variant="outline">Rename session</Button>
          </DialogTrigger>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>Rename session</DialogTitle>
              <DialogDescription>The name shows in the tab bar and the sidebar.</DialogDescription>
            </DialogHeader>
            <div className="flex flex-col gap-2">
              <Label htmlFor="ds-dialog-name">Name</Label>
              <Input id="ds-dialog-name" defaultValue="api-server" />
            </div>
            <DialogFooter>
              <DialogClose asChild>
                <Button variant="ghost">Cancel</Button>
              </DialogClose>
              <DialogClose asChild>
                <Button>Save</Button>
              </DialogClose>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      </Row>
      <Row label="AlertDialog">
        <AlertDialog>
          <AlertDialogTrigger asChild>
            <Button variant="outline">
              <Trash2 aria-hidden />
              Delete worktree
            </Button>
          </AlertDialogTrigger>
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>Delete worktree feature/canvas?</AlertDialogTitle>
              <AlertDialogDescription>
                Uncommitted changes in this worktree are lost. The branch stays.
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>Cancel</AlertDialogCancel>
              {/* Losing uncommitted changes is hard to undo: buttons.md puts it on destructive. */}
              <AlertDialogAction className="bg-destructive-fill text-destructive-foreground hover:bg-destructive-fill/90">
                Delete
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      </Row>
    </Pad>
  )
}

const SHEET_SIDES = ['top', 'right', 'bottom', 'left'] as const

export function SheetPreview() {
  return (
    <Pad className="gap-4">
      <Row label="side">
        {SHEET_SIDES.map((side) => (
          <Sheet key={side}>
            <SheetTrigger asChild>
              <Button variant="outline" size="sm" className="capitalize">
                {side}
              </Button>
            </SheetTrigger>
            <SheetContent side={side}>
              <SheetHeader>
                <SheetTitle>Session details</SheetTitle>
                <SheetDescription>Opened from the {side} edge.</SheetDescription>
              </SheetHeader>
              <dl className="grid grid-cols-[96px_1fr] gap-2 px-4 text-xs">
                <dt className="text-muted-foreground">Shell</dt>
                <dd>zsh</dd>
                <dt className="text-muted-foreground">Started</dt>
                <dd className="tabular-nums">09:12</dd>
              </dl>
              <SheetFooter>
                <SheetClose asChild>
                  <Button variant="outline">Close</Button>
                </SheetClose>
              </SheetFooter>
            </SheetContent>
          </Sheet>
        ))}
      </Row>
      <Caption>Sheets slide on --ease-drawer. Escape or the overlay closes them.</Caption>
    </Pad>
  )
}
/* ---------------------------------------------------------- Mobile sheet */

type SheetView = 'model'

const MODELS = ['Sonnet 5.5', 'Opus 5.5', 'Haiku 5.5'] as const

export function MobileSheetPreview() {
  const [open, setOpen] = useState(false)
  const [model, setModel] = useState<string>(MODELS[0])
  const [fast, setFast] = useState(false)
  const nav = useSheetStack<SheetView>('ds-mobile-sheet', open, (view) => view)
  return (
    <Pad className="gap-4">
      <Row label="MobileSheet">
        <Sheet open={open} onOpenChange={setOpen}>
          <SheetTrigger asChild>
            <Button variant="outline">Session settings</Button>
          </SheetTrigger>
          <MobileSheetContent
            title={nav.top === 'model' ? 'Model' : 'Session settings'}
            nav={nav}
            onEscapeKeyDown={nav.onEscapeKeyDown}
          >
            {nav.top === 'model' ? (
              <SheetGroup>
                {MODELS.map((name) => (
                  <SheetRow
                    key={name}
                    title={name}
                    accessory="check"
                    selected={model === name}
                    role="radio"
                    onSelect={() => {
                      setModel(name)
                      nav.pop()
                    }}
                  />
                ))}
              </SheetGroup>
            ) : (
              <SheetGroup label="Agent">
                <SheetRow
                  title="Model"
                  value={model}
                  icon={
                    <SheetIconWell>
                      <Cpu />
                    </SheetIconWell>
                  }
                  subview="model"
                  onSelect={() => nav.push('model')}
                />
                <SheetSwitchRow
                  title="Fast mode"
                  subtitle="Shorter answers, lower cost"
                  icon={
                    <SheetIconWell>
                      <Zap />
                    </SheetIconWell>
                  }
                  checked={fast}
                  onCheckedChange={setFast}
                />
              </SheetGroup>
            )}
          </MobileSheetContent>
        </Sheet>
      </Row>
      <Caption>Phone bottom sheet with a view stack: Model pushes a subview, Back pops it.</Caption>
    </Pad>
  )
}

/* --------------------------------------------------------- Image gallery */

function screenshot(label: string, hue: number): string {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="960" height="600"><rect width="960" height="600" fill="hsl(${hue} 30% 22%)"/><text x="48" y="96" font-family="sans-serif" font-size="40" fill="white">${label}</text></svg>`
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`
}

const GALLERY: GalleryImage[] = [
  {
    src: screenshot('Login form, 390px', 220),
    alt: 'Login form at 390px',
    fileName: 'login-390.png'
  },
  {
    src: screenshot('Login form, 1440px', 160),
    alt: 'Login form at 1440px',
    fileName: 'login-1440.png'
  },
  { src: screenshot('Error state', 0), alt: 'Login error state', fileName: 'login-error.png' }
]

export function ImageGalleryPreview() {
  const [openIndex, setOpenIndex] = useState<number | null>(null)
  const [opener, setOpener] = useState<HTMLElement | null>(null)
  return (
    <Pad className="gap-4">
      <Row label="gallery">
        {GALLERY.map((image, index) => (
          <button
            key={image.fileName}
            type="button"
            aria-label={`Open ${image.alt}`}
            className="overflow-hidden rounded-lg border border-border"
            onClick={(event) => {
              setOpener(event.currentTarget)
              setOpenIndex(index)
            }}
          >
            <img src={image.src} alt="" className="h-16 w-24 object-cover" />
          </button>
        ))}
      </Row>
      <ImageGalleryLightbox
        images={GALLERY}
        openIndex={openIndex}
        opener={opener}
        onClose={() => {
          setOpenIndex(null)
          setOpener(null)
        }}
        onDownload={(image) => toast(`Saved ${image.fileName}`)}
      />
      <Caption>Arrow keys and the side buttons step through; download names the file.</Caption>
    </Pad>
  )
}
