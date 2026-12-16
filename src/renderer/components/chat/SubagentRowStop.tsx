import { useState } from 'react'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle
} from '@/components/ui/alert-dialog'
import type { ToolCall } from '@/lib/acp-api'
import { type SubagentStatus, subagentTitle } from './subagent-strip'
import { TrayStopButton } from './TrayRow'
import { useStopSubagent } from './use-stop-subagent'

/**
 * The phone sheet's stop control beside a subagent row: a 36px square that
 * asks before it stops the subagent, since a tap on a list is easy to miss
 * (Wonder "P6 Phone Stop Confirm"). Desktop rows stop without asking.
 */
export function SubagentRowStop({
  toolCall,
  status
}: {
  toolCall: ToolCall
  status: SubagentStatus
}): React.JSX.Element | null {
  const { canStop, stopping, stop } = useStopSubagent(toolCall, status)
  const [confirming, setConfirming] = useState(false)
  if (!canStop) return null
  return (
    <>
      <TrayStopButton
        label={`Stop ${subagentTitle(toolCall)}`}
        id={toolCall.toolCallId}
        stopping={stopping}
        onStop={() => setConfirming(true)}
        iconSize={15}
        className="ml-0 size-9 rounded-[10px] pointer-coarse:after:absolute pointer-coarse:after:-inset-1 pointer-coarse:after:content-['']"
      />
      <AlertDialog open={confirming} onOpenChange={setConfirming}>
        {/* Wonder "P6": a 16px-radius popover card, 20px padding, Cancel and Stop side by side. */}
        <AlertDialogContent className="w-[calc(100%-4rem)] gap-4 border-0 bg-popover p-5 shadow-[0_0_0_0.5px_var(--popover-edge),0_12px_32px_rgb(0_0_0/0.6)]">
          <AlertDialogHeader className="gap-1.5 space-y-0 text-left">
            <AlertDialogTitle className="text-[17px] font-medium leading-normal">
              Stop agent?
            </AlertDialogTitle>
            <AlertDialogDescription className="text-[15px] leading-normal">
              Its work so far is kept.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter className="grid grid-cols-2 gap-2 space-x-0">
            <AlertDialogCancel className="mt-0 h-11 rounded-[10px] border-0 bg-muted text-[15px] font-medium shadow-[0_0_0_0.5px_var(--popover-edge)]">
              Cancel
            </AlertDialogCancel>
            <AlertDialogAction
              className="h-11 rounded-[10px] bg-destructive-fill text-[15px] font-medium text-destructive-foreground hover:bg-destructive-fill/90"
              onClick={stop}
            >
              Stop
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}
