import { Button } from '@/components/ui/button'
import { ProgressBar } from '@/components/ui/progress-bar'
import { toast } from '@/components/ui/sonner'
import { Caption, Pad, Row } from './kit'

/* ----------------------------------------------------------------- Toasts */

export function ToastPreview() {
  return (
    <Pad className="gap-4">
      <Row label="type">
        <Button variant="outline" size="sm" onClick={() => toast('Session renamed to api-server')}>
          Message
        </Button>
        <Button variant="outline" size="sm" onClick={() => toast.success('Pushed 3 commits')}>
          Success
        </Button>
        <Button
          variant="outline"
          size="sm"
          onClick={() => toast.error('Push rejected', { description: 'Pull first, then retry.' })}
        >
          Error
        </Button>
        <Button
          variant="outline"
          size="sm"
          onClick={() => toast.warning('Disk almost full', { description: '2 GB left' })}
        >
          Warning
        </Button>
        <Button
          variant="outline"
          size="sm"
          onClick={() => toast.info('Update ready', { description: 'Restart to apply.' })}
        >
          Info
        </Button>
      </Row>
      <Row label="flow">
        <Button
          variant="outline"
          size="sm"
          onClick={() =>
            toast('Terminal closed', {
              action: { label: 'Undo', onClick: () => toast.success('Terminal restored') }
            })
          }
        >
          With action
        </Button>
        <Button
          variant="outline"
          size="sm"
          onClick={() =>
            toast.promise(new Promise((resolve) => window.setTimeout(resolve, 1400)), {
              loading: 'Cloning repository…',
              success: 'Cloned into ~/code/demo',
              error: 'Clone failed'
            })
          }
        >
          Promise
        </Button>
      </Row>
      <Caption>Real sonner Toaster from components/ui/sonner, no richColors.</Caption>
    </Pad>
  )
}
/* --------------------------------------------------------------- Progress */

export function ProgressPreview() {
  return (
    <Pad className="gap-4">
      <Row label="0%" className="flex-nowrap">
        <ProgressBar label="Download progress" value={0} />
      </Row>
      <Row label="3%, min 4" className="flex-nowrap">
        <ProgressBar label="Download progress" value={3} minVisible={4} />
      </Row>
      <Row label="42%" className="flex-nowrap">
        <ProgressBar label="Download progress" value={42} valueText="42% complete" />
      </Row>
      <Row label="100%" className="flex-nowrap">
        <ProgressBar label="Download progress" value={100} fillClassName="bg-success-fill" />
      </Row>
      <Row label="indeterminate" className="flex-nowrap">
        <ProgressBar label="Installing agent" />
      </Row>
      <Caption>
        4px track on bg-muted. Without a value a sliver moves, also under reduced motion.
      </Caption>
    </Pad>
  )
}
