import {
  fillCopy,
  REMOTE_ACCESS_COPY
} from '@/components/settings/remote-access/remote-access-copy'
import { useRemoteAccessSummary } from '@/components/settings/remote-access/use-remote-access-summary'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle
} from '@/components/ui/dialog'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { AddComputerSteps, type AddComputerTab } from './AddComputerSteps'

export interface AddComputerDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  /** The tab it opens on: Pair again asks for a link. */
  initialTab?: AddComputerTab
}

/**
 * Add a computer in a sheet: what it does for this computer, the free spots
 * left, the three ways (`AddComputerSteps`) and Close. The Remote popover and
 * the host picker open it. The Rune twin is `add_computer_sheet`.
 */
export function AddComputerDialog(props: AddComputerDialogProps): React.JSX.Element {
  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      <DialogContent className="max-w-md" data-testid="add-computer-sheet">
        <AddComputerSheet initialTab={props.initialTab} onClose={() => props.onOpenChange(false)} />
      </DialogContent>
    </Dialog>
  )
}

/** The sheet's words and steps; mounted only while it shows. */
function AddComputerSheet(props: {
  initialTab?: AddComputerTab
  onClose: () => void
}): React.JSX.Element {
  const summary = useRemoteAccessSummary()
  const entitlement = useTroupeConnectStore((s) => s.entitlement)
  const spots =
    summary.signedIn && entitlement?.plan === 'free'
      ? fillCopy('addComputer.spots', {
          left: Math.max(0, entitlement.maxHosts - entitlement.activeHosts),
          max: entitlement.maxHosts
        })
      : null
  return (
    <>
      <DialogHeader>
        <DialogTitle>{REMOTE_ACCESS_COPY['addComputer.title']}</DialogTitle>
        <DialogDescription>
          {fillCopy('addComputer.body', { name: summary.name })}
          {spots && <span className="mt-1 block">{spots}</span>}
        </DialogDescription>
      </DialogHeader>
      <AddComputerSteps initialTab={props.initialTab} onLinkOpened={props.onClose} />
      <DialogFooter>
        <Button type="button" variant="secondary" size="sm" onClick={props.onClose}>
          {REMOTE_ACCESS_COPY['addComputer.close']}
        </Button>
      </DialogFooter>
    </>
  )
}
