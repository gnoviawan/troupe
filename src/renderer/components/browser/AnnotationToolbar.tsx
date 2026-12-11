import { useCallback, useEffect, useRef, useState } from 'react'
import { toast } from 'sonner'
import {
  Camera,
  Check,
  ChevronDown,
  Copy,
  Crop,
  Eye,
  EyeOff,
  MessageSquare,
  Pause,
  Ruler,
  Square,
  Trash2,
  X
} from '@/components/icons'
import { Button } from '@/components/ui/button'
import {
  MENU_CONTENT_CLASS,
  MENU_ITEM_CLASS,
  MENU_MOTION_CLASS,
  MENU_SHORTCUT_CLASS,
  OVERLAY_PANEL_SURFACE_CLASS
} from '@/components/ui/menu-styles'
import {
  FOCUS_RING_CLASS,
  PANEL_ICON_BUTTON_CLASS,
  SEGMENTED_TRACK_CLASS,
  segmentClass
} from '@/components/ui/panel-styles'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { browserAnnotationsSync, browserTabAnnotationCmd } from '@/lib/browser-api'
import { copyableRulerGuides, formatAnnotationsForClipboard } from '@/lib/browser-screenshot'
import { copyText } from '@/lib/copy-text'
import { logFrontendError } from '@/lib/log-api'
import { isMac } from '@/lib/platform'
import { cn } from '@/lib/utils'
import {
  type AnnotateTool,
  type RulerAxis,
  useBrowserSessionStore
} from '@/stores/browser-session-store'

interface AnnotationToolbarProps {
  browserTabId: string
  copiedScreenshot?: boolean
  onExit: () => void
  onCaptureVisible: () => Promise<void>
}

const DIRECT_TOOLS: ReadonlyArray<{
  id: 'comment' | 'rectangle'
  label: string
  shortcut: string
}> = [
  { id: 'comment', label: 'Comment', shortcut: 'C' },
  { id: 'rectangle', label: 'Rectangle', shortcut: 'R' }
]

const RULER_ORIENTATIONS: ReadonlyArray<{
  axis: RulerAxis
  label: string
}> = [
  { axis: 'vertical', label: 'Vertical ruler' },
  { axis: 'horizontal', label: 'Horizontal ruler' }
]

function RulerOrientationIcon({
  axis,
  size = 14
}: {
  axis: RulerAxis
  size?: number
}): React.JSX.Element {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.6}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
      data-ruler-axis-icon={axis}
    >
      {axis === 'vertical' ? (
        <>
          <rect x="9" y="3" width="6" height="18" rx="1" />
          <path d="M9 7.5h2.5M9 12h3.5M9 16.5h2.5" />
        </>
      ) : (
        <>
          <rect x="3" y="9" width="18" height="6" rx="1" />
          <path d="M7.5 9v2.5M12 9v3.5M16.5 9v2.5" />
        </>
      )}
    </svg>
  )
}

export function AnnotationToolbar({
  browserTabId,
  copiedScreenshot = false,
  onExit,
  onCaptureVisible
}: AnnotationToolbarProps): React.JSX.Element {
  const tab = useBrowserSessionStore((s) => s.tabs.get(browserTabId))
  const setAnnotateTool = useBrowserSessionStore((s) => s.setAnnotateTool)
  const setRulerAxis = useBrowserSessionStore((s) => s.setRulerAxis)
  const setStandaloneScreenshotArea = useBrowserSessionStore((s) => s.setStandaloneScreenshotArea)
  const bumpScreenshotAreaToken = useBrowserSessionStore((s) => s.bumpScreenshotAreaToken)
  const toggleAnimationsPaused = useBrowserSessionStore((s) => s.toggleAnimationsPaused)
  const togglePinsHidden = useBrowserSessionStore((s) => s.togglePinsHidden)
  const removePendingAnnotation = useBrowserSessionStore((s) => s.removePendingAnnotation)
  const setRulerGuides = useBrowserSessionStore((s) => s.setRulerGuides)
  const clearPendingAnnotations = useBrowserSessionStore((s) => s.clearPendingAnnotations)

  const [copied, setCopied] = useState(false)
  const [queueOpen, setQueueOpen] = useState(false)
  const [rulerOpen, setRulerOpen] = useState(false)
  const copyTimerRef = useRef<number | null>(null)

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current)
      }
    }
  }, [])

  const activeTool = tab?.annotateTool ?? 'comment'
  const rulerAxis = tab?.rulerAxis ?? 'vertical'
  const paused = tab?.animationsPaused ?? false
  const pinsHidden = tab?.pinsHidden ?? false
  const pending = tab?.pendingAnnotations ?? []
  const rulers = copyableRulerGuides(tab?.rulerGuides)
  const count = pending.length + rulers.length

  const sendCmd = useCallback(
    (cmd: Parameters<typeof browserTabAnnotationCmd>[1]) => {
      void browserTabAnnotationCmd(browserTabId, cmd).then((res) => {
        if (!res.success && res.code !== 'NOT_TAURI') {
          void logFrontendError({
            level: 'warn',
            message: `browserTabAnnotationCmd(${cmd.type}) failed: ${res.error}`,
            source: 'AnnotationToolbar'
          })
        }
      })
    },
    [browserTabId]
  )

  const selectTool = (tool: AnnotateTool) => {
    setAnnotateTool(browserTabId, tool)
    sendCmd({ type: 'set_tool', tool })
  }

  const selectRulerOrientation = (axis: RulerAxis) => {
    setRulerAxis(browserTabId, axis)
    setAnnotateTool(browserTabId, 'ruler')
    sendCmd({ type: 'set_tool', tool: 'ruler', axis })
    setRulerOpen(false)
  }

  const handleTogglePause = () => {
    const next = toggleAnimationsPaused(browserTabId)
    sendCmd({ type: 'set_pause', paused: next })
  }

  const handleTogglePins = () => {
    const next = togglePinsHidden(browserTabId)
    sendCmd({ type: 'set_pins_hidden', hidden: next })
  }

  const handleRemoveSingle = (annotationId: string) => {
    removePendingAnnotation(browserTabId, annotationId)
    sendCmd({ type: 'clear', ids: [annotationId] })
    void browserAnnotationsSync('delete', [annotationId])
  }

  const handleClearAll = () => {
    const ids = pending.map((item) => item.id)
    clearPendingAnnotations(browserTabId)
    sendCmd({ type: 'clear' })
    if (ids.length > 0) {
      void browserAnnotationsSync('delete', ids)
    }
    setQueueOpen(false)
  }

  const handleRemoveGuide = (guideId: string) => {
    const current = useBrowserSessionStore.getState().getTab(browserTabId)?.rulerGuides ?? []
    setRulerGuides(
      browserTabId,
      current.filter((g) => g.id !== guideId)
    )
    sendCmd({ type: 'clear', ids: [guideId] })
  }

  const handleCopy = async () => {
    const latest = useBrowserSessionStore.getState().getTab(browserTabId)
    const items = latest?.pendingAnnotations ?? []
    const placed = latest?.rulerGuides ?? []
    const total = items.length + copyableRulerGuides(placed).length
    if (total === 0) return
    const text = formatAnnotationsForClipboard(latest?.url ?? '', items, placed)
    const ok = await copyText(text)
    if (!ok) {
      toast.error('Could not copy annotations to clipboard.')
      void logFrontendError({
        level: 'warn',
        message: 'annotation copy failed: every clipboard strategy failed',
        source: 'AnnotationToolbar'
      })
      return
    }
    if (copyTimerRef.current !== null) {
      window.clearTimeout(copyTimerRef.current)
    }
    setCopied(true)
    copyTimerRef.current = window.setTimeout(() => {
      setCopied(false)
      copyTimerRef.current = null
    }, 1600)
    const cropCount = items.filter((item) => Boolean(item.cropPath)).length
    toast.success(
      `Copied ${total} ${total === 1 ? 'annotation' : 'annotations'}`,
      cropCount > 0
        ? {
            description: `Includes ${cropCount} saved crop ${cropCount === 1 ? 'path' : 'paths'}.`
          }
        : undefined
    )
  }

  const areaHint = isMac ? '⇧⌘A' : 'Ctrl+Shift+A'
  const visibleHint = isMac ? '⇧⌘S' : 'Ctrl+Shift+S'

  return (
    <div
      data-testid="browser-annotation-toolbar"
      className="flex h-10 w-full items-center justify-between gap-2 border-b border-border/80 bg-background px-2"
    >
      <div className="flex min-w-0 items-center gap-2">
        <button
          type="button"
          onClick={onExit}
          aria-label="Exit annotate mode"
          className={cn(
            'inline-flex h-7 shrink-0 items-center gap-1 rounded-md bg-control-fill px-2 text-xs font-medium text-foreground shadow-control transition-colors duration-150 ease-out hover:bg-control-fill-hover',
            FOCUS_RING_CLASS
          )}
        >
          <X size={12} aria-hidden="true" />
          <span className="hidden sm:inline">Done</span>
        </button>

        <div className="h-[18px] w-[0.5px] shrink-0 bg-border" />

        <div
          role="tablist"
          aria-label="Annotation tools"
          className={cn(SEGMENTED_TRACK_CLASS, 'h-7 shrink-0 bg-card')}
        >
          {DIRECT_TOOLS.map((tool) => {
            const selected = activeTool === tool.id
            return (
              <button
                key={tool.id}
                type="button"
                role="tab"
                aria-selected={selected}
                aria-label={tool.label}
                onClick={() => selectTool(tool.id)}
                title={`${tool.label} (${tool.shortcut})`}
                className={cn(segmentClass(selected), 'h-[22px] gap-1 px-2')}
              >
                {tool.id === 'comment' ? (
                  <MessageSquare size={12} aria-hidden="true" />
                ) : (
                  <Square size={12} aria-hidden="true" />
                )}
                <span className="hidden md:inline">{tool.label}</span>
              </button>
            )
          })}

          <Popover open={rulerOpen} onOpenChange={setRulerOpen}>
            <PopoverTrigger asChild>
              <button
                type="button"
                role="tab"
                aria-selected={activeTool === 'ruler'}
                aria-haspopup="menu"
                aria-expanded={rulerOpen}
                aria-label="Ruler"
                data-testid="annotation-ruler-trigger"
                title="Ruler (M)"
                className={cn(
                  segmentClass(activeTool === 'ruler' || rulerOpen),
                  'h-[22px] gap-1 px-2'
                )}
              >
                {activeTool === 'ruler' ? (
                  <RulerOrientationIcon axis={rulerAxis} size={12} />
                ) : (
                  <Ruler size={12} aria-hidden="true" />
                )}
                <span className="hidden md:inline">Ruler</span>
                <ChevronDown size={10} className="opacity-70" aria-hidden="true" />
              </button>
            </PopoverTrigger>
            <PopoverContent
              align="start"
              sideOffset={6}
              role="menu"
              aria-label="Ruler orientation"
              className={cn(MENU_CONTENT_CLASS, MENU_MOTION_CLASS, 'w-48')}
            >
              {RULER_ORIENTATIONS.map((option) => {
                const picked = activeTool === 'ruler' && rulerAxis === option.axis
                return (
                  <button
                    key={option.axis}
                    type="button"
                    role="menuitemradio"
                    aria-checked={picked}
                    data-state={picked ? 'checked' : 'unchecked'}
                    data-testid={`annotation-ruler-option-${option.axis}`}
                    onClick={() => selectRulerOrientation(option.axis)}
                    className={cn(
                      MENU_ITEM_CLASS,
                      'w-full justify-between text-foreground',
                      picked
                        ? 'bg-foreground/10 hover:bg-foreground/10'
                        : 'hover:bg-foreground/[0.06]'
                    )}
                  >
                    <span className="inline-flex items-center gap-2">
                      <RulerOrientationIcon axis={option.axis} size={14} />
                      <span>{option.label}</span>
                    </span>
                  </button>
                )
              })}
            </PopoverContent>
          </Popover>
        </div>

        <div className="hidden h-[18px] w-[0.5px] shrink-0 bg-border lg:block" />

        <div className="hidden items-center gap-1 lg:flex">
          <button
            type="button"
            onClick={() => {
              bumpScreenshotAreaToken(browserTabId)
              setStandaloneScreenshotArea(browserTabId, false)
              selectTool('screenshot-area')
            }}
            aria-label="Screenshot area"
            title={`Screenshot area (${areaHint})`}
            className={cn(
              'inline-flex h-7 items-center gap-1.5 rounded-md px-2 text-xs font-medium transition-colors duration-150 ease-out',
              FOCUS_RING_CLASS,
              activeTool === 'screenshot-area'
                ? 'bg-control-fill text-foreground shadow-control'
                : 'text-muted-foreground hover:bg-foreground/[0.04] hover:text-foreground'
            )}
          >
            <Crop size={12} aria-hidden="true" />
            <span>Area</span>
            <span className={MENU_SHORTCUT_CLASS}>{areaHint}</span>
          </button>
          <button
            type="button"
            onClick={() => void onCaptureVisible()}
            aria-label="Screenshot visible viewport"
            title={`Screenshot visible (${visibleHint})`}
            className={cn(
              'inline-flex h-7 items-center gap-1.5 rounded-md px-2 text-xs font-medium text-muted-foreground transition-colors duration-150 ease-out hover:bg-foreground/[0.04] hover:text-foreground',
              FOCUS_RING_CLASS
            )}
          >
            <Camera size={12} aria-hidden="true" />
            <span>Visible</span>
          </button>
        </div>
      </div>

      <div className="flex shrink-0 items-center gap-1">
        {copiedScreenshot && (
          <span
            role="status"
            aria-live="polite"
            data-testid="browser-screenshot-copied-pill"
            className="inline-flex h-6 shrink-0 items-center gap-1 rounded-md border border-success/20 bg-success/10 px-2 text-xs font-medium text-success"
          >
            <Check size={12} aria-hidden="true" />
            <span>Copied</span>
          </span>
        )}
        {paused ? (
          <button
            type="button"
            onClick={handleTogglePause}
            aria-label="Resume page animations"
            title="Resume animations (P)"
            className={cn(
              'inline-flex h-7 items-center gap-1.5 rounded-full bg-warning/15 px-2.5 text-xs font-medium text-warning transition-colors duration-150 ease-out hover:bg-warning/20',
              FOCUS_RING_CLASS
            )}
          >
            <span className="size-1.5 rounded-full bg-warning" />
            <span>Paused</span>
          </button>
        ) : (
          <button
            type="button"
            onClick={handleTogglePause}
            aria-label="Pause page animations"
            title="Pause animations (P)"
            className={PANEL_ICON_BUTTON_CLASS}
          >
            <Pause size={13} />
          </button>
        )}

        <Tooltip>
          <TooltipTrigger asChild>
            <button
              type="button"
              onClick={handleTogglePins}
              aria-label={pinsHidden ? 'Show annotations & guides' : 'Hide annotations & guides'}
              aria-pressed={pinsHidden}
              title={pinsHidden ? 'Show annotations & guides (H)' : 'Hide annotations & guides (H)'}
              className={cn(
                PANEL_ICON_BUTTON_CLASS,
                pinsHidden && 'bg-control-fill text-foreground shadow-control'
              )}
            >
              <span className="t-icon-swap" data-state={pinsHidden ? 'b' : 'a'}>
                <span className="t-icon" data-icon="a">
                  <Eye size={14} />
                </span>
                <span className="t-icon" data-icon="b">
                  <EyeOff size={14} />
                </span>
              </span>
            </button>
          </TooltipTrigger>
          <TooltipContent side="bottom">
            {pinsHidden ? 'Show annotations & guides (H)' : 'Hide annotations & guides (H)'}
          </TooltipContent>
        </Tooltip>

        {count > 0 && (
          <Popover open={queueOpen} onOpenChange={setQueueOpen}>
            <PopoverTrigger asChild>
              <button
                type="button"
                aria-label={`View ${count} pending annotations`}
                className={cn(
                  'inline-flex h-7 items-center gap-1 rounded-md bg-control-fill px-2 font-mono text-xs font-medium text-foreground shadow-control transition-colors duration-150 ease-out hover:bg-control-fill-hover',
                  FOCUS_RING_CLASS
                )}
              >
                <span>{count}</span>
                <ChevronDown size={11} className="text-muted-foreground" />
              </button>
            </PopoverTrigger>
            <PopoverContent
              align="end"
              sideOffset={6}
              className={cn(
                OVERLAY_PANEL_SURFACE_CLASS,
                MENU_MOTION_CLASS,
                'w-96 overflow-hidden border-0 p-0'
              )}
            >
              <div className="flex items-center justify-between border-b border-border/80 px-3.5 py-2.5">
                <div className="flex items-center gap-2">
                  <span className="text-sm font-medium text-foreground">Annotations</span>
                  <span className="rounded-full bg-primary/15 px-2 py-0.5 font-mono text-xs font-medium text-primary">
                    {count} pending
                  </span>
                </div>
                <button
                  type="button"
                  onClick={handleClearAll}
                  className={cn(
                    'rounded text-xs font-medium text-muted-foreground hover:text-foreground',
                    FOCUS_RING_CLASS
                  )}
                >
                  Clear all
                </button>
              </div>
              <div className="max-h-72 divide-y divide-border/70 overflow-y-auto">
                {pending.map((item) => (
                  <div key={item.id} className="flex items-start gap-2.5 px-3.5 py-2.5">
                    <span
                      className={cn(
                        'mt-0.5 flex size-5 shrink-0 items-center justify-center rounded-full font-mono text-xs font-medium text-primary-foreground',
                        item.kind === 'guide' ? 'bg-destructive' : 'bg-primary-fill'
                      )}
                    >
                      {item.num}
                    </span>
                    <div className="min-w-0 flex-1">
                      <p className="text-xs font-medium leading-5 text-foreground">
                        {item.comment}
                      </p>
                      <p className="truncate font-mono text-xs text-muted-foreground">
                        {item.elementPath || item.element}
                        {item.meta ? ` · ${item.meta}` : ''}
                      </p>
                    </div>
                    {item.cropDataUrl && (
                      <img
                        src={item.cropDataUrl}
                        alt=""
                        className="h-8 w-12 shrink-0 rounded object-cover ring-1 ring-border"
                      />
                    )}
                    <button
                      type="button"
                      aria-label={`Remove comment ${item.num}`}
                      onClick={() => handleRemoveSingle(item.id)}
                      className={cn(
                        'flex size-6 shrink-0 items-center justify-center rounded text-muted-foreground transition-colors duration-150 ease-out hover:bg-foreground/[0.06] hover:text-destructive',
                        FOCUS_RING_CLASS
                      )}
                    >
                      <Trash2 size={12} />
                    </button>
                  </div>
                ))}
                {rulers.map((guide, idx) => (
                  <div
                    key={guide.id}
                    data-testid="annotation-queue-guide"
                    className="flex items-start gap-2.5 px-3.5 py-2.5"
                  >
                    <span className="mt-0.5 flex size-5 shrink-0 items-center justify-center rounded-full bg-destructive font-mono text-xs font-medium text-primary-foreground">
                      {pending.length + idx + 1}
                    </span>
                    <div className="min-w-0 flex-1">
                      <p className="inline-flex items-center gap-1.5 text-xs font-medium leading-5 text-foreground">
                        <RulerOrientationIcon axis={guide.axis} size={12} />
                        <span>
                          {guide.axis === 'vertical' ? 'Vertical' : 'Horizontal'} guide ·{' '}
                          {guide.axis === 'vertical' ? 'x' : 'y'} = {guide.positionPx}px
                        </span>
                      </p>
                      {(guide.targetSelector || typeof guide.deltaPx === 'number') && (
                        <p className="truncate font-mono text-xs text-muted-foreground">
                          {guide.targetSelector ?? ''}
                          {typeof guide.deltaPx === 'number' && guide.deltaPx !== 0
                            ? `${guide.targetSelector ? ' · ' : ''}${guide.deltaPx > 0 ? '+' : ''}${guide.deltaPx}px off`
                            : ''}
                        </p>
                      )}
                    </div>
                    <button
                      type="button"
                      aria-label={`Remove guide ${pending.length + idx + 1}`}
                      onClick={() => handleRemoveGuide(guide.id)}
                      className={cn(
                        'flex size-6 shrink-0 items-center justify-center rounded text-muted-foreground transition-colors duration-150 ease-out hover:bg-foreground/[0.06] hover:text-destructive',
                        FOCUS_RING_CLASS
                      )}
                    >
                      <Trash2 size={12} />
                    </button>
                  </div>
                ))}
              </div>
              <div className="flex items-center justify-between border-t border-border/80 bg-card px-3.5 py-2.5">
                <span className="text-xs text-muted-foreground">
                  Copies selectors, ruler guides + saved crop paths
                </span>
                <Button type="button" variant="default" size="sm" onClick={() => void handleCopy()}>
                  <Copy size={12} aria-hidden="true" />
                  Copy ({count})
                </Button>
              </div>
            </PopoverContent>
          </Popover>
        )}

        <Button
          type="button"
          variant={count > 0 ? 'default' : 'outline'}
          size="sm"
          disabled={count === 0}
          onClick={() => void handleCopy()}
          aria-label={count > 0 ? `Copy ${count} annotations` : 'Copy annotations'}
          title="Copy annotations to clipboard"
          data-testid="annotation-copy-button"
          className="h-7 gap-1.5 px-2.5 text-xs"
        >
          <span className="t-icon-swap" data-state={copied ? 'b' : 'a'}>
            <span className="t-icon" data-icon="a">
              <Copy size={12} aria-hidden="true" />
            </span>
            <span className="t-icon" data-icon="b">
              <Check size={12} aria-hidden="true" />
            </span>
          </span>
          <span>{copied ? 'Copied' : 'Copy'}</span>
        </Button>
      </div>
    </div>
  )
}
