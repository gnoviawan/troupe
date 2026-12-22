import { useCallback, useState } from 'react'
import { toast } from 'sonner'
import { Check, Copy } from '@/components/icons'
import { IconActionButton } from '@/components/ui/icon-action-button'
import { IconSwap } from '@/components/ui/icon-swap'
import { copyText } from '@/lib/copy-text'

interface CopyActionProps {
  /** Read on press, so the button never holds a stale copy of an edited block. */
  text: () => string
  disabled?: boolean
}

/** Copy for a code block's header, with a Copied tick for 1.5 s. */
export function CopyAction({ text, disabled = false }: CopyActionProps): React.JSX.Element {
  const [copied, setCopied] = useState(false)

  const copy = useCallback(() => {
    const value = text()
    if (!value || disabled) return
    void copyText(value).then((ok) => {
      if (!ok) {
        toast.error('Failed to copy')
        return
      }
      setCopied(true)
      setTimeout(() => setCopied(false), 1500)
    })
  }, [text, disabled])

  return (
    <IconActionButton
      label={copied ? 'Copied' : 'Copy'}
      onClick={copy}
      disabled={disabled}
      size="sm"
    >
      <IconSwap iconKey={copied}>{copied ? <Check className="text-success" /> : <Copy />}</IconSwap>
    </IconActionButton>
  )
}
