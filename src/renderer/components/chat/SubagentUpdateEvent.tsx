import { motion, useReducedMotion } from 'framer-motion'
import { useEffect, useMemo, useRef, useState } from 'react'
import {
  Bot,
  Check,
  ChevronDown,
  GitBranch,
  HelpCircle,
  MessageSquare,
  Square,
  X
} from '@/components/icons'
import { Button } from '@/components/ui/button'
import { CollapseExpandMotion } from '@/components/ui/collapse-expand-motion'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import type { SubagentUpdate, SubagentUpdateItem } from '@/lib/subagent-update'
import { cn } from '@/lib/utils'
import { useAcpStore, useAgentIcon, useAgentTemplateId } from '@/stores/acp-store'
import { AgentGlyph } from './AgentGlyph'
import { CHEVRON_TRANSITION } from './chat-motion'

const PILL_CLASS =
  'flex items-center gap-1.5 rounded-full border border-border/60 bg-muted/40 px-2.5 py-0.5 text-xs text-muted-foreground shadow-2xs transition-colors duration-150 ease-out group-hover:border-border group-hover:text-foreground/80'

function CountBadge({
  icon: Icon,
  count,
  word,
  className
}: {
  icon: typeof Check
  count: number
  word: string
  className: string
}): React.JSX.Element | null {
  if (count === 0) return null
  return (
    <span className="flex items-center gap-0.5">
      <Icon size={11} className={className} aria-hidden="true" />
      <span className={cn('leading-none', className)}>{count}</span>
      <span className="sr-only">{word}</span>
    </span>
  )
}

function updateCounts(items: SubagentUpdateItem[]): {
  completed: number
  failed: number
  stopped: number
  questions: number
  messages: number
} {
  const counts = { completed: 0, failed: 0, stopped: 0, questions: 0, messages: 0 }
  for (const item of items) {
    if (item.kind === 'settled') {
      if (item.state === 'completed') counts.completed += 1
      else if (item.state === 'failed') counts.failed += 1
      else counts.stopped += 1
    } else if (item.kind === 'question') counts.questions += 1
    else counts.messages += 1
  }
  return counts
}

function statusFor(item: SubagentUpdateItem): {
  word: string
  icon: typeof Check
  tone: string
} {
  if (item.kind === 'message') {
    return { word: 'Says', icon: MessageSquare, tone: 'text-muted-foreground' }
  }
  if (item.kind === 'question') {
    return { word: 'Asks', icon: HelpCircle, tone: 'text-warning' }
  }
  if (item.state === 'completed') return { word: 'Done', icon: Check, tone: 'text-success' }
  if (item.state === 'failed') return { word: 'Failed', icon: X, tone: 'text-destructive' }
  return { word: 'Stopped', icon: Square, tone: 'text-muted-foreground' }
}

function itemBody(item: SubagentUpdateItem): string | null {
  if (item.kind === 'message') return item.text
  if (item.kind === 'question') return item.question
  return item.error ?? item.excerpt ?? null
}

function SubagentUpdateAvatar({ item }: { item: SubagentUpdateItem }): React.JSX.Element {
  const agentId = item.agentId ?? null
  const templateId = useAgentTemplateId(agentId, item.configId)
  const icon = useAgentIcon(agentId, item.configId)
  return (
    <span className="flex size-7 shrink-0 items-center justify-center rounded-full border border-border bg-muted">
      <AgentGlyph templateId={templateId} icon={icon} size={16} />
    </span>
  )
}

function QuestionActions({ item }: { item: SubagentUpdateItem }): React.JSX.Element {
  const pending = useAcpStore((s) =>
    item.kind === 'question' ? s.pendingQuestions[item.questionId] : undefined
  )
  const answerQuestion = useAcpStore((s) => s.answerQuestion)
  if (item.kind !== 'question') return <></>
  if (!pending) {
    return <span className="text-xs text-muted-foreground">Answered</span>
  }
  return (
    <div className="flex flex-wrap gap-1.5">
      {item.options.map((label) => (
        <Button
          key={label}
          type="button"
          variant="secondary"
          size="xs"
          className="pointer-coarse:min-h-11"
          onClick={() => void answerQuestion(item.questionId, [label])}
        >
          {label}
        </Button>
      ))}
    </div>
  )
}

function SubagentUpdateRow({ item }: { item: SubagentUpdateItem }): React.JSX.Element {
  const status = statusFor(item)
  const StatusIcon = status.icon
  const body = itemBody(item)
  return (
    <li className="flex items-start gap-3 rounded-lg px-2.5 py-2 transition-colors hover:bg-foreground/[0.03] motion-reduce:transition-none">
      <SubagentUpdateAvatar item={item} />
      <div className="min-w-0 flex-1 space-y-1">
        <div className="flex min-w-0 items-baseline gap-2">
          <span className="min-w-0 flex-1 truncate text-sm font-medium text-foreground">
            {item.title}
          </span>
          <span className={cn('flex shrink-0 items-center gap-1 text-xs', status.tone)}>
            <StatusIcon size={12} aria-hidden="true" />
            <span>{status.word}</span>
          </span>
        </div>
        {item.kind === 'settled' && (item.branch || item.diffStat) && (
          <div className="flex min-w-0 items-center gap-1.5 text-xs text-muted-foreground">
            {item.branch && (
              <span className="flex min-w-0 items-center gap-1">
                <GitBranch size={11} aria-hidden="true" />
                <span className="truncate">{item.branch}</span>
              </span>
            )}
            {item.diffStat && <span className="shrink-0">{item.diffStat}</span>}
          </div>
        )}
        {body && (
          <p
            className={cn(
              'whitespace-pre-wrap break-words text-xs',
              item.kind === 'settled'
                ? item.error
                  ? 'line-clamp-2 text-destructive'
                  : 'line-clamp-2 text-muted-foreground'
                : 'text-foreground'
            )}
          >
            {body}
          </p>
        )}
        {item.kind === 'question' && <QuestionActions item={item} />}
      </div>
    </li>
  )
}

/**
 * Timeline event for a host-recorded batch of orchestrated sub-agent updates.
 * The durable prompt text stays available behind "Show prompt", while the row
 * itself is not a user-authored bubble and carries no message actions.
 */
export function SubagentUpdateEvent({
  update,
  promptText
}: {
  update: SubagentUpdate
  promptText: string
}): React.JSX.Element {
  const pendingQuestions = useAcpStore((s) => s.pendingQuestions)
  const hasPendingQuestion = useMemo(
    () =>
      update.items.some(
        (item) => item.kind === 'question' && Boolean(pendingQuestions[item.questionId])
      ),
    [pendingQuestions, update.items]
  )
  const [open, setOpen] = useState(hasPendingQuestion)
  const userToggled = useRef(false)
  useEffect(() => {
    if (hasPendingQuestion && !userToggled.current) setOpen(true)
  }, [hasPendingQuestion])
  const [showPrompt, setShowPrompt] = useState(false)
  const reduced = useReducedMotion() ?? false
  const [contentVisible, setContentVisible] = useState(open || reduced)
  useEffect(() => {
    if (reduced) {
      setContentVisible(true)
      return
    }
    if (!open) {
      setContentVisible(false)
      return
    }
    const frame = requestAnimationFrame(() => setContentVisible(true))
    return () => cancelAnimationFrame(frame)
  }, [open, reduced])

  const counts = updateCounts(update.items)
  const label =
    update.items.length === 1 ? '1 sub-agent update' : `${update.items.length} sub-agent updates`

  return (
    <Collapsible
      open={open}
      onOpenChange={(next) => {
        userToggled.current = true
        setOpen(next)
      }}
      className="w-full py-2"
    >
      <CollapsibleTrigger className="group flex min-h-8 w-full items-center gap-3 outline-none transition-colors duration-150 ease-out focus-visible:ring-2 focus-visible:ring-focus-ring pointer-coarse:min-h-11">
        <span aria-hidden="true" className="h-px flex-1 bg-border" />
        <span className={PILL_CLASS}>
          <Bot size={12} aria-hidden="true" />
          <span className="font-medium">{label}</span>
          <span className="flex items-center gap-1.5">
            <CountBadge
              icon={Check}
              count={counts.completed}
              word="completed"
              className="text-success"
            />
            <CountBadge icon={X} count={counts.failed} word="failed" className="text-destructive" />
            <CountBadge
              icon={Square}
              count={counts.stopped}
              word="stopped"
              className="text-muted-foreground"
            />
            <CountBadge
              icon={HelpCircle}
              count={counts.questions}
              word="asking"
              className="text-warning"
            />
            <CountBadge
              icon={MessageSquare}
              count={counts.messages}
              word="messaging"
              className="text-muted-foreground"
            />
          </span>
          <motion.span
            aria-hidden="true"
            className="flex shrink-0"
            animate={{ rotate: open ? 180 : 0 }}
            transition={reduced ? { duration: 0 } : CHEVRON_TRANSITION}
          >
            <ChevronDown size={12} />
          </motion.span>
        </span>
        <span aria-hidden="true" className="h-px flex-1 bg-border" />
      </CollapsibleTrigger>
      <CollapsibleContent forceMount className="overflow-hidden">
        <CollapseExpandMotion open={open} motion="chat">
          <div
            className={cn(
              'transition-[opacity,filter] ease-[var(--ease-smooth-out)] motion-reduce:transition-none',
              open ? 'duration-[250ms]' : 'duration-150',
              contentVisible ? 'opacity-100 blur-0' : 'opacity-0 blur-[2px]'
            )}
          >
            <ol className="space-y-1 py-2">
              {update.items.map((item, index) => (
                <SubagentUpdateRow key={`${item.kind}:${item.runId}:${index}`} item={item} />
              ))}
            </ol>
            <div className="px-2.5 pb-1 pt-1">
              <Button
                type="button"
                variant="ghost"
                size="xs"
                className="pointer-coarse:min-h-11"
                onClick={() => setShowPrompt((v) => !v)}
              >
                {showPrompt ? 'Hide prompt' : 'Show prompt'}
              </Button>
            </div>
            {showPrompt && (
              <pre className="scroller-thin mx-2.5 mt-1 max-h-56 overflow-auto whitespace-pre-wrap break-words rounded-lg border border-border/60 bg-muted/40 px-3 py-2.5 font-mono text-xs leading-relaxed text-muted-foreground">
                {promptText}
              </pre>
            )}
          </div>
        </CollapseExpandMotion>
      </CollapsibleContent>
    </Collapsible>
  )
}
