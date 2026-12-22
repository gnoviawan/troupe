import { memo } from 'react'
import { TerminalSquare } from '@/components/icons'
import type { BackgroundCommand } from '@/lib/acp-api'
import { useToolCallRevealStore } from '@/stores/tool-call-reveal-store'
import { TrayStatusMark } from './agents-tray-parts'
import { BackgroundCommandElapsed } from './subagent-time'
import { TrayAvatar, TrayRow } from './TrayRow'

interface BackgroundCommandRowProps {
  sessionId: string
  command: BackgroundCommand
  /** Runs before the chat scrolls to the card (the tray collapses). */
  onOpen?: () => void
}

/**
 * One command the agent left running, in the agents tray: terminal glyph with
 * a status mark, title, the command line, "Running" or "Ended" and elapsed
 * time. Shows its tool call card in the chat. An ended command steps back to
 * the muted ink and has no mark.
 */
function BackgroundCommandRowComponent({
  sessionId,
  command,
  onOpen
}: BackgroundCommandRowProps): React.JSX.Element {
  const running = command.state === 'running'
  const title = command.title || command.command || 'Command'
  return (
    <TrayRow
      attr={{ name: 'data-background-command-row', id: command.toolCallId }}
      onOpen={() => {
        onOpen?.()
        useToolCallRevealStore.getState().reveal(sessionId, command.toolCallId)
      }}
      avatar={
        <TrayAvatar muted={!running}>
          <TerminalSquare
            size={16}
            strokeWidth={2}
            className={running ? 'text-muted-foreground' : undefined}
          />
          <TrayStatusMark kind={running ? 'running' : null} />
        </TrayAvatar>
      }
      title={title}
      muted={!running}
      detail={
        command.command ? (
          <span className="truncate font-mono text-xs leading-[1.33333] text-muted-foreground">
            {command.command}
          </span>
        ) : undefined
      }
      status={running ? 'Running' : 'Ended'}
      elapsed={<BackgroundCommandElapsed command={command} />}
    />
  )
}

export const BackgroundCommandRow = memo(BackgroundCommandRowComponent)
