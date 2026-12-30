import type { DeviceAccess, PairingCreateReply } from '@shared/types/generated/protocol'
import { QRCodeSVG } from 'qrcode.react'
import { useState } from 'react'
import { Check, Copy } from '@/components/icons'
import { ServerQrPanel } from '@/components/ServerQrPanel'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle
} from '@/components/ui/dialog'
import { copyText } from '@/lib/copy-text'
import type { ServerRemotePolicy } from '@/lib/tauri-runtime'
import { cn } from '@/lib/utils'
import { ConflictReason, Tag } from './parts'
import { fillCopy, REMOTE_ACCESS_COPY } from './remote-access-copy'

type Choice = 'github' | 'pair'

/** Why "Pair without GitHub" is off, and which control on the page fixes it. */
export interface PairBlock {
  reason: string
  /** The anchor "Change" focuses; none when nothing on this page can fix it. */
  focusAnchor?: string
}

export interface AddDeviceSheetProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  name: string
  login: string | null
  /** `https://app.usetroupe.dev/c/{hostId}` while linked; `null` otherwise. */
  githubLink: string | null
  /** Why the GitHub option has no link yet, and what fixes it. */
  githubBlock: PairBlock | null
  pairBlock: PairBlock | null
  pairAllowWrites: boolean
  remotePolicy: ServerRemotePolicy
  createPairing?: (access: DeviceAccess) => Promise<PairingCreateReply>
  /** Close the sheet, then focus a control on the page. */
  onFocus: (anchorId: string) => void
}

/** Show the link without its scheme, as the mockup does. */
function displayLink(url: string): string {
  return url.replace(/^https?:\/\//, '')
}

/** "Add a device" (spec section 2.3, Section 4): sign in with GitHub, or pair. */
export function AddDeviceSheet(props: AddDeviceSheetProps): React.JSX.Element {
  const [choice, setChoice] = useState<Choice>('github')
  const [copied, setCopied] = useState(false)
  const pairDisabled = props.pairBlock !== null
  const focus = (anchor?: string): (() => void) | undefined =>
    anchor
      ? () => {
          props.onOpenChange(false)
          // Let the dialog unmount its focus trap before moving focus.
          window.setTimeout(() => props.onFocus(anchor), 0)
        }
      : undefined

  const option = (value: Choice, disabled: boolean, children: React.ReactNode) => (
    <div
      className={cn(
        'rounded-lg px-4 py-3 transition-colors duration-150',
        choice === value && !disabled
          ? 'bg-foreground/[0.03] ring-1 ring-foreground/[0.12]'
          : 'ring-[0.5px] ring-border',
        disabled && 'opacity-80'
      )}
    >
      {children}
    </div>
  )

  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      <DialogContent className="max-w-lg [&>*]:min-w-0">
        <DialogHeader>
          <DialogTitle>{REMOTE_ACCESS_COPY['addDevice.title']}</DialogTitle>
          <DialogDescription className="sr-only">
            {REMOTE_ACCESS_COPY['addDevice.github']} · {REMOTE_ACCESS_COPY['addDevice.pair']}
          </DialogDescription>
        </DialogHeader>
        <div
          role="radiogroup"
          aria-label={REMOTE_ACCESS_COPY['addDevice.title']}
          className="flex flex-col gap-3"
        >
          {option(
            'github',
            false,
            <>
              <label className="flex cursor-pointer items-start gap-2.5">
                <input
                  type="radio"
                  name="add-device"
                  className="mt-0.5 accent-foreground"
                  checked={choice === 'github'}
                  onChange={() => setChoice('github')}
                />
                <span className="min-w-0 flex-1">
                  <span className="flex flex-wrap items-center gap-2 text-sm font-medium text-foreground">
                    {REMOTE_ACCESS_COPY['addDevice.github']}
                    <Tag>{REMOTE_ACCESS_COPY['addDevice.github.recommended']}</Tag>
                  </span>
                  <span className="mt-0.5 block text-xs text-muted-foreground">
                    {props.login
                      ? fillCopy('addDevice.github.line', { login: props.login, name: props.name })
                      : REMOTE_ACCESS_COPY['addDevice.github.signedOut']}
                  </span>
                </span>
              </label>
              {choice === 'github' && props.githubLink && (
                <div className="mt-3 flex flex-col gap-3 pl-6">
                  <div className="flex items-center gap-4">
                    <div
                      className="rounded-lg bg-primary-foreground p-2"
                      data-testid="add-device-github-qr"
                    >
                      <QRCodeSVG value={props.githubLink} size={128} level="M" marginSize={2} />
                    </div>
                    <p className="text-xs text-muted-foreground">
                      {REMOTE_ACCESS_COPY['addDevice.github.hint']}
                    </p>
                  </div>
                  <div className="flex items-center gap-2 rounded-md bg-background px-3 py-1.5 shadow-[inset_0_0_0_0.5px_oklch(var(--border))]">
                    <span className="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
                      {displayLink(props.githubLink)}
                    </span>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-xs"
                      aria-label={REMOTE_ACCESS_COPY['addDevice.copy']}
                      onClick={() =>
                        void copyText(props.githubLink ?? '').then((ok) => setCopied(ok))
                      }
                    >
                      {copied ? <Check size={12} /> : <Copy size={12} />}
                    </Button>
                  </div>
                </div>
              )}
              {choice === 'github' && !props.githubLink && props.githubBlock && (
                <div className="pl-6">
                  <ConflictReason
                    reason={props.githubBlock.reason}
                    onChange={focus(props.githubBlock.focusAnchor)}
                  />
                </div>
              )}
            </>
          )}
          {option(
            'pair',
            pairDisabled,
            <>
              <label
                className={cn(
                  'flex items-start gap-2.5',
                  pairDisabled ? 'cursor-not-allowed' : 'cursor-pointer'
                )}
              >
                <input
                  type="radio"
                  name="add-device"
                  className="mt-0.5 accent-foreground"
                  disabled={pairDisabled}
                  checked={choice === 'pair'}
                  onChange={() => setChoice('pair')}
                  aria-describedby={pairDisabled ? 'add-device-pair-reason' : undefined}
                />
                <span className="min-w-0 flex-1">
                  <span
                    className={cn(
                      'block text-sm font-medium',
                      pairDisabled ? 'text-muted-foreground' : 'text-foreground'
                    )}
                  >
                    {REMOTE_ACCESS_COPY['addDevice.pair']}
                  </span>
                  <span className="mt-0.5 block text-xs text-muted-foreground">
                    {fillCopy('addDevice.pair.description', { name: props.name })}
                  </span>
                </span>
              </label>
              {props.pairBlock && (
                <div className="pl-6">
                  <ConflictReason
                    id="add-device-pair-reason"
                    reason={props.pairBlock.reason}
                    onChange={focus(props.pairBlock.focusAnchor)}
                  />
                </div>
              )}
              {choice === 'pair' && !pairDisabled && (
                <div className="mt-3 pl-6">
                  <ServerQrPanel
                    enabled={props.open}
                    allowWrites={props.pairAllowWrites}
                    remotePolicy={props.remotePolicy}
                    createPairing={props.createPairing}
                  />
                </div>
              )}
            </>
          )}
        </div>
        <DialogFooter>
          <Button type="button" variant="secondary" onClick={() => props.onOpenChange(false)}>
            {REMOTE_ACCESS_COPY['addDevice.done']}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
