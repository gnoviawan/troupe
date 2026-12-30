import { motion, useReducedMotion } from 'framer-motion'
import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { toast } from 'sonner'
import { ConnectorLogo, connectorBrand } from '@/components/chat/composer/connector-logos'
import {
  AlertCircle,
  Bot,
  Brain,
  ChevronRight,
  ExternalLink,
  FilePen,
  FileText,
  FolderInput,
  Globe,
  HelpCircle,
  MessageSquare,
  Plug,
  Search,
  Shuffle,
  Sparkles,
  TerminalSquare,
  Trash2,
  Wrench
} from '@/components/icons'
import { CollapseExpandMotion } from '@/components/ui/collapse-expand-motion'
import { IconActionButton } from '@/components/ui/icon-action-button'
import { ShimmerText } from '@/components/ui/shimmer-text'
import { Spinner } from '@/components/ui/spinner'
import { useMcpServerIcons } from '@/hooks/use-mcp-server-icons'
import type { ContentBlock, DiffContent, ToolCall, ToolCallContent } from '@/lib/acp-api'
import { resolveDiffLanguage } from '@/lib/diff-highlight'
import { type FilePathResolutionContext, openFilePathFromTerminal } from '@/lib/file-path-links'
import { logFrontendError } from '@/lib/log-api'
import { cn } from '@/lib/utils'
import { useToolCallReveal } from '@/stores/tool-call-reveal-store'
import { MediaBlocks } from './ChatMessage'
import { CHAT_ROW_ICON, CHAT_ROW_MIN_H } from './chat-layout'
import { CHEVRON_TRANSITION, revealRing } from './chat-motion'
import { DiffPreview } from './DiffPreview'
import { EditDiffBlock } from './EditDiffBlock'
import { HighlightedCode } from './highlighted-code'
import { useSubagentSurface } from './subagent-surface-context'
import { BackgroundCommandElapsed } from './subagent-time'
import {
  prettyJsonResult,
  prettyPrintsJson,
  type ToolIconName,
  toolIconName
} from './tool-call-format'
import { humanToolTitle } from './tool-call-names'
import { askUserAnswer, askUserAnswerLine } from './tool-call-results'
import {
  describeToolCall,
  firstString,
  isToolCallRunning,
  READABLE_TEXT_KEYS,
  readableOutput,
  toolCallPath
} from './tool-call-summary'
import { useBackgroundCommand } from './use-background-command'

type ToolIconComponent = React.ComponentType<{ size?: number | string; className?: string }>

const ICONS: Record<ToolIconName, ToolIconComponent> = {
  read: FileText,
  edit: FilePen,
  delete: Trash2,
  move: FolderInput,
  search: Search,
  execute: TerminalSquare,
  think: Brain,
  fetch: Globe,
  switch: Shuffle,
  agent: Bot,
  question: HelpCircle,
  chat: MessageSquare,
  mcp: Plug,
  skill: Sparkles,
  tool: Wrench
}

function renderContentBlock(
  block: ContentBlock,
  key: number,
  language?: string,
  jsonResults = false
): React.JSX.Element {
  if (block.type === 'text' && language) {
    return <ResultBlock key={key} text={block.text ?? ''} language={language} />
  }
  if (block.type === 'text') {
    // A JSON result (an MCP tool's response) reads as indented code, not prose.
    const json = jsonResults ? prettyJsonResult(block.text ?? '') : null
    if (json !== null) return <ResultBlock key={key} text={json} />
    return (
      <div key={key} className="whitespace-pre-wrap break-words text-xs text-foreground/90">
        {block.text ?? ''}
      </div>
    )
  }
  return <MediaBlocks key={key} blocks={[block]} />
}

/**
 * Best-effort extraction of a readable string from an unrecognized
 * ToolCallContent item. Tries common text keys directly, then one level of
 * nesting (e.g. { output: { text: '...' } }). Returns null when nothing is
 * found so the caller can render nothing instead of a bracketed type label.
 * Shares `READABLE_TEXT_KEYS` + `firstString` with `readableOutput` to prevent
 * drift between the structured-content and raw-output extraction paths.
 */
function extractItemText(item: ToolCallContent): string | null {
  const record = item as Record<string, unknown>
  const direct = firstString(record, READABLE_TEXT_KEYS)
  if (direct) return direct
  for (const k of READABLE_TEXT_KEYS) {
    const v = record[k]
    if (v && typeof v === 'object') {
      const nested = firstString(v as Record<string, unknown>, READABLE_TEXT_KEYS)
      if (nested) return nested
    }
  }
  return null
}

function diffContent(item: ToolCallContent): DiffContent {
  const d = item as { path: string; oldText?: string | null; newText: string }
  return { path: d.path, oldText: d.oldText ?? null, newText: d.newText }
}

/** Render one `ToolCallContent` item. */
export function renderContentItem(
  item: ToolCallContent,
  key: number,
  language?: string,
  stream?: { terminalOutput?: string; terminalExitCode?: number | null },
  jsonResults = false
): React.JSX.Element | null {
  if (item.type === 'diff') {
    return <DiffPreview key={key} diff={diffContent(item)} />
  }
  if (item.type === 'content') {
    const c = item as { content?: ContentBlock }
    return c.content ? renderContentBlock(c.content, key, language, jsonResults) : null
  }
  if (item.type === 'terminal') {
    const terminalId = (item as { terminalId?: string }).terminalId
    const output = stream?.terminalOutput
    const exitCode = stream?.terminalExitCode
    return (
      <div key={key} className="space-y-1">
        <div className="rounded border border-border/40 px-2 py-1 text-xs text-muted-foreground">
          {terminalId ? `Terminal ${terminalId}` : 'Terminal'}
          {typeof exitCode === 'number' ? ` · exit ${exitCode}` : ''}
        </div>
        {output ? (
          <pre className="scroller-thin max-h-72 overflow-auto overscroll-contain whitespace-pre-wrap break-words rounded border border-border/40 bg-background/60 px-2 py-1.5 font-mono text-xs leading-relaxed text-foreground/90">
            {output}
          </pre>
        ) : null}
      </div>
    )
  }
  // Unrecognized content type: try to surface any readable text the item
  // carries before giving up. Never render the raw type name as a bracketed
  // label — that leaks internal names into the chat UI.
  const text = extractItemText(item)
  if (text) {
    return (
      <div key={key} className="whitespace-pre-wrap break-words text-xs text-foreground/90">
        {text}
      </div>
    )
  }
  return null
}

/**
 * The ring that marks a tool card the agents tray just revealed (Wonder "S15
 * Background Command Revealed"): a 1px `primary` outline at radius 12 with a
 * soft `primary` glow (15% alpha, 16px blur), an overlay that fades in over
 * 150ms, holds for 1.2s and fades out over 400ms. It is an overlay whose
 * opacity moves, never an animated shadow. Under reduced motion it shows
 * without the fades for the same hold. Mount it with a new `key` for each
 * reveal; the card does not clip while it shows, so the glow reaches past it.
 */
function RevealRing(): React.JSX.Element {
  const reduced = useReducedMotion() ?? false
  const ring = revealRing(reduced)
  return (
    <motion.span
      aria-hidden="true"
      data-reveal-ring=""
      initial={ring.initial}
      animate={ring.animate}
      transition={ring.transition}
      className="pointer-events-none absolute inset-0 z-10 rounded-xl border border-primary shadow-[0_0_16px_oklch(var(--primary)/0.15)]"
    />
  )
}

/** Long enough for the turn and work run around a revealed card to expand. */
const REVEAL_SCROLL_DELAY_MS = 250

/** Human-friendly elapsed time for a settled tool call. */
function formatDuration(ms: number): string {
  if (ms < 1000) return `${Math.max(0, Math.round(ms))}ms`
  if (ms < 60_000) return `${(ms / 1000).toFixed(1)}s`
  return `${Math.round(ms / 1000)}s`
}

const RESULT_BLOCK_CLASS =
  'scroller-thin max-h-72 overflow-auto overscroll-contain whitespace-pre-wrap break-words rounded border border-border/40 bg-background/60 px-2 py-1.5 font-mono text-xs leading-relaxed text-foreground/90'

/**
 * Readable tool result text (e.g. command output, search hits, a diff/patch).
 * File reads pass a `language` so the contents render syntax highlighted.
 */
function ResultBlock({ text, language }: { text: string; language?: string }): React.JSX.Element {
  if (language) {
    return <HighlightedCode code={text} language={language} className={RESULT_BLOCK_CLASS} />
  }
  return <pre className={RESULT_BLOCK_CLASS}>{text}</pre>
}

/** Shiki language for a file read's contents; other kinds keep plain output. */
function readLanguage(toolCall: ToolCall): string | undefined {
  if (toolCall.kind !== 'read') return undefined
  const path = toolCallPath(toolCall)
  return path ? resolveDiffLanguage(path) : undefined
}

interface ToolCallCardProps {
  toolCall: ToolCall
  /** Filesystem roots used to resolve an "Open file" action on file tool calls. */
  filePathContext?: FilePathResolutionContext
}

/** Kinds whose `rawInput` carries a file path worth offering to open in the editor. */
const FILE_OPEN_KINDS = new Set(['read', 'edit', 'delete', 'move'])

/**
 * Best-effort extraction of a file path from a tool call's `rawInput`, using
 * the shared `PATH_KEYS` set so the chip's primary path and the open-file
 * button stay in sync. Falls back to `diffInfo(content).path` for edit calls
 * whose path lives only in the diff content. Returns undefined when no
 * path-like field is present.
 */
function toolCallFilePath(toolCall: ToolCall): string | undefined {
  if (!FILE_OPEN_KINDS.has(toolCall.kind ?? '')) return undefined
  return toolCallPath(toolCall)
}

/** One empty list, so a card with no content keeps a stable `content` across renders. */
const NO_CONTENT: ToolCallContent[] = []

interface ToolCallDetailProps {
  detailItems: ToolCallContent[]
  language: string | undefined
  jsonResults: boolean
  resultText: string
  terminalOutput: string
  terminalExitCode: number | undefined
}

/**
 * The open card's body. A component of its own, so a collapsed card never
 * builds it: the JSON pretty-printer runs once the card opens, and again only
 * when the result changes (#2473).
 */
function ToolCallDetail({
  detailItems,
  language,
  jsonResults,
  resultText,
  terminalOutput,
  terminalExitCode
}: ToolCallDetailProps): React.JSX.Element {
  const items = useMemo(() => {
    const stream = {
      ...(terminalOutput ? { terminalOutput } : {}),
      ...(terminalExitCode !== undefined ? { terminalExitCode } : {})
    }
    return detailItems.map((item, i) => renderContentItem(item, i, language, stream, jsonResults))
  }, [detailItems, language, terminalOutput, terminalExitCode, jsonResults])
  const prettyResult = useMemo(
    () => (jsonResults && resultText ? prettyJsonResult(resultText) : null),
    [jsonResults, resultText]
  )
  return (
    <div
      data-testid="tool-call-detail"
      className="ml-4 flex flex-col gap-1.5 border-l border-border/50 px-2 pb-2 pt-1.5"
    >
      {detailItems.length > 0 ? (
        items
      ) : resultText ? (
        <ResultBlock text={prettyResult ?? resultText} language={language} />
      ) : terminalOutput ? (
        <ResultBlock
          text={
            terminalExitCode === undefined
              ? terminalOutput
              : `${terminalOutput}\nexit ${terminalExitCode}`
          }
          language={language}
        />
      ) : null}
    </div>
  )
}

function ToolCallCardComponent({
  toolCall,
  filePathContext
}: ToolCallCardProps): React.JSX.Element {
  const reduced = useReducedMotion() ?? false
  const Icon = ICONS[toolIconName(toolCall)]
  const icons = useMcpServerIcons()
  const mcpServer = humanToolTitle(toolCall, false)
  const mcpDetail = mcpServer?.icon === 'mcp' ? mcpServer.detail : null
  const mcpBrand = mcpDetail ? connectorBrand(mcpDetail) : null
  const mcpSrc = mcpDetail && !mcpBrand ? icons.byName(mcpDetail) : undefined
  const [brokenMcpSrc, setBrokenMcpSrc] = useState<string | null>(null)
  const content = toolCall.content ?? NO_CONTENT
  const hasContent = content.length > 0
  const hasDiff = content.some((item) => item.type === 'diff')
  const terminalOutput = typeof toolCall.terminalOutput === 'string' ? toolCall.terminalOutput : ''
  const terminalExitCode =
    typeof toolCall.terminalExitCode === 'number' ? toolCall.terminalExitCode : undefined
  const stream = {
    ...(terminalOutput ? { terminalOutput } : {}),
    ...(terminalExitCode !== undefined ? { terminalExitCode } : {})
  }
  // Show the readable RESULT only — never the raw input or the JSON envelope.
  // Structured content (diffs/text) is canonical; otherwise extract the output.
  const resultText = hasContent ? '' : readableOutput(toolCall.rawOutput)
  const status = toolCall.status
  const failed = status === 'failed'
  // Diffs render as inline blocks. Anything else the call carries (text,
  // terminal output) stays behind the collapsible row.
  const inlineDiff = hasDiff
  // Kept across renders, so an open card's body formats its results once per change.
  const detailItems = useMemo(
    () => (inlineDiff ? content.filter((item) => item.type !== 'diff') : content),
    [inlineDiff, content]
  )
  const hasDetail =
    detailItems.length > 0 || (!inlineDiff && resultText.length > 0) || terminalOutput.length > 0

  // Collapsed by default for a clean, scannable list; a click reveals details.
  // Settle time is stamped only on an observed transition, so history-loaded
  // cards never show a bogus duration.
  const [open, setOpen] = useState(false)
  const [endedAt, setEndedAt] = useState<number | null>(null)
  const running = isToolCallRunning(toolCall)
  const settled = status === 'completed' || status === 'failed'
  const prevSettled = useRef(settled)
  useEffect(() => {
    if (prevSettled.current === settled) return
    if (settled) setEndedAt(Date.now())
    prevSettled.current = settled
  }, [settled])

  const startedAt = typeof toolCall.timestamp === 'number' ? toolCall.timestamp : null
  const durationMs = endedAt != null && startedAt != null ? endedAt - startedAt : null
  // The tool call finished or its turn ended, but its command still runs.
  const background = useBackgroundCommand(toolCall.toolCallId)
  const inBackground = background?.state === 'running' ? background : null

  // The agents tray's Background row shows this card: open it, scroll to it and ring it
  // once the turn and work run around it have expanded.
  const rowRef = useRef<HTMLDivElement>(null)
  const { sessionId } = useSubagentSurface()
  const revealNonce = useToolCallReveal(sessionId, (id) => id === toolCall.toolCallId)
  useEffect(() => {
    if (revealNonce === null) return
    if (hasDetail) setOpen(true)
    const timer = setTimeout(
      () => rowRef.current?.scrollIntoView?.({ block: 'center' }),
      REVEAL_SCROLL_DELAY_MS
    )
    return () => clearTimeout(timer)
  }, [revealNonce, hasDetail])

  const { verb, primary, detail, diffStat } = describeToolCall(toolCall)
  const language = readLanguage(toolCall)
  const jsonResults = prettyPrintsJson(toolCall)
  const label = `${verb} ${primary}`.trim()
  // An answered `ask_user` keeps what the user chose under its question.
  const answer = askUserAnswer(toolCall)
  const answerLine = askUserAnswerLine(answer)

  const openFilePath = filePathContext ? toolCallFilePath(toolCall) : undefined
  const openFileAt = useCallback(
    (path: string, line?: number) => {
      if (!filePathContext) return
      void openFilePathFromTerminal(line ? `${path}:${line}` : path, filePathContext)
        .then((result) => {
          if (!result.ok) toast.error(result.message)
        })
        .catch((error: unknown) => {
          void logFrontendError({
            level: 'warn',
            source: 'ToolCallCard.openFile',
            message: `Failed to open ${path}: ${String(error)}`
          })
          toast.error('Failed to open file from chat.')
        })
    },
    [filePathContext]
  )
  const openFile = useCallback(() => {
    if (openFilePath) openFileAt(openFilePath)
  }, [openFilePath, openFileAt])

  if (inlineDiff && !hasDetail) {
    return (
      <div
        aria-busy={running || undefined}
        data-status={status}
        className="group/tool relative w-full overflow-hidden px-1"
      >
        {content.map((item, i) =>
          item.type === 'diff' ? (
            <EditDiffBlock
              key={i}
              diff={diffContent(item)}
              running={running}
              failed={failed}
              onOpenFile={filePathContext ? openFileAt : undefined}
            />
          ) : (
            renderContentItem(item, i, language, stream)
          )
        )}
      </div>
    )
  }

  // Row summary (icon + label + meta) lives inside the disclosure button so
  // clicking the label toggles details. The open-file button and chevron are
  // rendered as siblings outside the disclosure button — nesting a <button>
  // inside the disclosure <button> is invalid HTML, so they stay at the row
  // level. Visual order (icon, label, meta/diffStat, duration, alert,
  // chevron, open-file) is preserved by the flex container below.
  const rowSummary = inBackground ? (
    <>
      <Spinner size={13} decorative className="shrink-0 text-muted-foreground" />
      <span className="min-w-0 flex-1 truncate" title={inBackground.command ?? label}>
        <span className="text-muted-foreground">Running in background </span>
        <span className="font-medium text-foreground">{inBackground.command ?? primary}</span>
      </span>
    </>
  ) : (
    <>
      {mcpBrand ? (
        <ConnectorLogo brand={mcpBrand} size={13} />
      ) : mcpSrc && brokenMcpSrc !== mcpSrc ? (
        <img
          src={mcpSrc}
          alt=""
          width={13}
          height={13}
          draggable={false}
          data-mcp-icon={mcpDetail ?? ''}
          onError={() => setBrokenMcpSrc(mcpSrc)}
          className="size-[13px] shrink-0 rounded-sm object-contain"
        />
      ) : (
        <Icon
          size={13}
          className={cn('shrink-0', failed ? 'text-destructive' : 'text-muted-foreground')}
        />
      )}
      <span className="min-w-0 flex-1 truncate" title={label}>
        {running ? (
          <ShimmerText text={`${label}…`} className="block truncate" />
        ) : (
          <>
            {verb && <span className="text-muted-foreground">{verb} </span>}
            <span className={cn('font-medium', failed ? 'text-destructive' : 'text-foreground')}>
              {primary}
            </span>
          </>
        )}
      </span>
      {diffStat ? (
        <span className="shrink-0 text-2xs tabular-nums">
          <span className="text-success">+{diffStat.added}</span>
          {diffStat.removed > 0 && (
            <span className="text-destructive"> &minus;{diffStat.removed}</span>
          )}
        </span>
      ) : (
        detail && (
          <span className="shrink-0 text-2xs tabular-nums text-muted-foreground">{detail}</span>
        )
      )}
    </>
  )

  return (
    <>
      {inlineDiff ? (
        <div
          aria-busy={running || undefined}
          data-status={status}
          className="group/tool relative w-full overflow-hidden px-1"
        >
          {content.map((item, i) =>
            item.type === 'diff' ? (
              <EditDiffBlock
                key={i}
                diff={diffContent(item)}
                running={running}
                failed={failed}
                onOpenFile={filePathContext ? openFileAt : undefined}
              />
            ) : null
          )}
        </div>
      ) : null}
      <div
        ref={rowRef}
        aria-busy={running || inBackground !== null || undefined}
        data-status={status}
        data-background={inBackground ? 'running' : undefined}
        className={cn('group/tool relative w-full', revealNonce === null && 'overflow-hidden')}
      >
        {revealNonce !== null && <RevealRing key={revealNonce} />}
        <div>
          <div className={cn('flex items-center gap-2 px-1 text-xs', CHAT_ROW_MIN_H)}>
            {hasDetail ? (
              <button
                type="button"
                onClick={() => setOpen((v) => !v)}
                aria-expanded={open}
                className={cn(
                  'flex min-w-0 flex-1 items-center gap-2 text-left text-xs outline-none transition-colors hover:text-foreground active:text-foreground focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-focus-ring',
                  CHAT_ROW_MIN_H
                )}
              >
                {rowSummary}
              </button>
            ) : (
              <div className={cn('flex min-w-0 flex-1 items-center gap-2 text-xs', CHAT_ROW_MIN_H)}>
                {rowSummary}
              </div>
            )}
            {background ? (
              <BackgroundCommandElapsed command={background} className="min-w-[4.5ch] text-2xs" />
            ) : (
              durationMs != null && (
                <span className="min-w-[4.5ch] shrink-0 text-right text-2xs tabular-nums text-muted-foreground">
                  {formatDuration(durationMs)}
                </span>
              )
            )}
            {failed && <AlertCircle size={12} className="shrink-0 text-destructive" />}
            {hasDetail && (
              <motion.span
                aria-hidden="true"
                className="shrink-0 text-muted-foreground"
                animate={{ rotate: open ? 90 : 0 }}
                transition={reduced ? { duration: 0 } : CHEVRON_TRANSITION}
              >
                <ChevronRight size={13} />
              </motion.span>
            )}
            {openFilePath ? (
              <IconActionButton label="Open file" onClick={openFile} className={CHAT_ROW_ICON}>
                <ExternalLink />
              </IconActionButton>
            ) : null}
          </div>
          {answerLine !== null && (
            <div
              data-testid="ask-user-answer"
              className="ml-4 border-l border-border/50 px-2 pb-1.5 text-xs"
            >
              {answer?.cancelled ? (
                <span className="text-muted-foreground">{answerLine}</span>
              ) : (
                <>
                  <span className="text-muted-foreground">Answered </span>
                  <span className="whitespace-pre-wrap break-words font-medium text-foreground">
                    {answerLine}
                  </span>
                </>
              )}
            </div>
          )}
          {hasDetail && (
            <CollapseExpandMotion open={open} motion="chat">
              <ToolCallDetail
                detailItems={detailItems}
                language={language}
                jsonResults={jsonResults}
                resultText={resultText}
                terminalOutput={terminalOutput}
                terminalExitCode={terminalExitCode}
              />
            </CollapseExpandMotion>
          )}
        </div>
      </div>
    </>
  )
}

export const ToolCallCard = memo(ToolCallCardComponent)
