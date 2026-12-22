import { useCallback, useEffect, useId, useRef, useState } from 'react'
import { ChevronRight, Plus, X } from '@/components/icons'
import { Button } from '@/components/ui/button'
import { CollapseExpandMotion } from '@/components/ui/collapse-expand-motion'
import { Input } from '@/components/ui/input'
import { FOCUS_RING_CLASS } from '@/components/ui/panel-styles'
import {
  type FrontmatterMap,
  type FrontmatterValue,
  formatFrontmatterValue,
  isFrontmatterNested,
  parseScalarInput
} from '@/lib/markdown-frontmatter'
import { cn } from '@/lib/utils'

interface FrontmatterPropertiesProps {
  data: FrontmatterMap
  /** Locks the rows (a draft conflict awaits a decision). The header still folds them. */
  readOnly?: boolean
  onChange: (next: FrontmatterMap) => void
}

/** The folded header's line: the values of `status`, `type` and `created` that are set. */
function summarize(data: FrontmatterMap): string {
  return ['status', 'type', 'created']
    .map((key) => {
      const value = Object.hasOwn(data, key) ? data[key] : null
      if (value === null || Array.isArray(value) || isFrontmatterNested(value)) return ''
      return formatFrontmatterValue(value).trim()
    })
    .filter(Boolean)
    .join(' · ')
}

interface RemoveButtonProps {
  label: string
  onClick: () => void
  className?: string
}

/** A row's or a chip's remove button. With a mouse it shows on hover or focus. On touch it is
 * 28px wide and answers a finger over 44px. */
function RemoveButton({ label, onClick, className }: RemoveButtonProps): React.JSX.Element {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={onClick}
      className={cn(
        'relative flex size-5 shrink-0 items-center justify-center rounded-[5px] text-muted-foreground transition-[opacity,background-color] duration-150 ease-out hover:bg-foreground/[0.06]',
        'opacity-0 focus-visible:opacity-100 pointer-coarse:size-7 pointer-coarse:opacity-100',
        "pointer-coarse:after:absolute pointer-coarse:after:-inset-2 pointer-coarse:after:content-['']",
        FOCUS_RING_CLASS,
        className
      )}
    >
      <X className="size-3" aria-hidden="true" />
    </button>
  )
}

export function FrontmatterProperties({
  data,
  readOnly = false,
  onChange
}: FrontmatterPropertiesProps): React.JSX.Element {
  const baseId = useId()
  const dataRef = useRef(data)
  dataRef.current = data

  const [open, setOpen] = useState(false)
  const [adding, setAdding] = useState(false)
  const [draftKey, setDraftKey] = useState('')
  const [draftError, setDraftError] = useState<string | null>(null)
  /** In-progress scalar text while an input is focused (keyed by property name). */
  const [draftScalars, setDraftScalars] = useState<Record<string, string>>({})

  useEffect(() => {
    setDraftScalars((prev) => {
      const next: Record<string, string> = {}
      for (const key of Object.keys(prev)) {
        if (Object.hasOwn(data, key)) {
          next[key] = prev[key]
        }
      }
      return next
    })
  }, [data])

  const entries = Object.entries(data)

  const updateKey = useCallback(
    (key: string, value: FrontmatterValue) => {
      onChange({ ...dataRef.current, [key]: value })
    },
    [onChange]
  )

  const removeKey = useCallback(
    (key: string) => {
      const next = { ...dataRef.current }
      delete next[key]
      onChange(next)
    },
    [onChange]
  )

  const removeArrayItem = useCallback(
    (key: string, index: number) => {
      const current = dataRef.current[key]
      if (!Array.isArray(current)) return
      const next = current.filter((_, i) => i !== index)
      onChange({ ...dataRef.current, [key]: next })
    },
    [onChange]
  )

  const commitAdd = useCallback(() => {
    const key = draftKey.trim()
    if (!key) {
      setDraftError('Key cannot be empty')
      return
    }
    if (Object.hasOwn(dataRef.current, key)) {
      setDraftError('Key already exists')
      return
    }
    onChange({ ...dataRef.current, [key]: '' })
    setDraftKey('')
    setDraftError(null)
    setAdding(false)
  }, [draftKey, onChange])

  const cancelAdd = useCallback(() => {
    setAdding(false)
    setDraftKey('')
    setDraftError(null)
  }, [])

  const commitScalar = useCallback(
    (key: string) => {
      const draft = draftScalars[key]
      if (draft === undefined) return
      updateKey(key, parseScalarInput(draft))
      setDraftScalars((prev) => {
        const next = { ...prev }
        delete next[key]
        return next
      })
    },
    [draftScalars, updateKey]
  )

  const summary = open ? '' : summarize(data)

  return (
    <section className="frontmatter-properties" aria-label="Properties">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen((shown) => !shown)}
        className={cn(
          'flex h-9 w-full items-center gap-2 rounded-lg bg-foreground/[0.03] px-3 text-left text-xs text-muted-foreground transition-colors duration-150 ease-out hover:bg-foreground/[0.06] pointer-coarse:h-11 pointer-coarse:text-[15px]',
          FOCUS_RING_CLASS
        )}
      >
        <ChevronRight
          size={12}
          aria-hidden="true"
          className={cn(
            'shrink-0 transition-transform duration-[250ms] ease-out motion-reduce:transition-none',
            open && 'rotate-90'
          )}
        />
        <span className="font-medium text-foreground">Properties</span>
        <span className="tabular-nums">{entries.length}</span>
        {summary && <span className="ml-auto min-w-0 truncate">{summary}</span>}
      </button>

      <CollapseExpandMotion open={open} motion="chat" clipOnlyWhileMoving>
        <div
          className={cn('px-1 pt-2', readOnly && 'pointer-events-none opacity-60')}
          aria-disabled={readOnly || undefined}
          // `inert` (React 18 types lack it; an empty string renders the
          // attribute) removes the fields from the tab order and a11y
          // tree so keyboard users cannot edit during a draft conflict.
          {...(readOnly ? ({ inert: '' } as Record<string, string>) : {})}
        >
          {entries.map(([key, value]) => {
            const fieldId = `${baseId}-${key}`
            const labelId = `${fieldId}-label`
            return (
              <div
                key={key}
                className="frontmatter-row group/row flex min-h-7 min-w-0 items-start gap-2 rounded-md pr-1 pl-2 text-xs transition-colors duration-150 ease-out hover:bg-foreground/[0.03] pointer-coarse:min-h-11 pointer-coarse:text-[15px]"
              >
                <label
                  id={labelId}
                  htmlFor={isFrontmatterNested(value) || Array.isArray(value) ? undefined : fieldId}
                  className="frontmatter-key shrink-0 truncate leading-7 text-muted-foreground pointer-coarse:leading-[44px]"
                  title={key}
                >
                  {key}
                </label>
                <div className="flex min-h-7 min-w-0 flex-1 items-center pointer-coarse:min-h-11">
                  {isFrontmatterNested(value) ? (
                    // biome-ignore lint/a11y/useSemanticElements: a labelled read-only value, not a form fieldset
                    <div
                      id={fieldId}
                      role="group"
                      aria-labelledby={labelId}
                      className="min-w-0 max-w-full whitespace-pre-wrap py-1.5 font-mono [overflow-wrap:anywhere]"
                      title="Nested value (read-only)"
                    >
                      {value.display}
                    </div>
                  ) : Array.isArray(value) ? (
                    // biome-ignore lint/a11y/useSemanticElements: a labelled list of chips, not a form fieldset
                    <div
                      id={fieldId}
                      role="group"
                      aria-labelledby={labelId}
                      className="flex min-w-0 max-w-full flex-wrap items-center gap-1 py-[3px] pointer-coarse:gap-x-2 pointer-coarse:gap-y-4 pointer-coarse:py-2"
                    >
                      {value.map((item, index) => (
                        <span
                          key={`${key}-${item}-${index}`}
                          className="group/chip relative inline-flex h-[22px] min-w-0 max-w-full items-center rounded-md bg-muted px-2 font-medium text-secondary-foreground pointer-coarse:h-7 pointer-coarse:pr-0"
                        >
                          <span className="min-w-0 truncate">{item}</span>
                          {/* Over the chip's end, so the chip keeps its width under the pointer. */}
                          <RemoveButton
                            label={`Remove ${item} from ${key}`}
                            onClick={() => removeArrayItem(key, index)}
                            className="absolute top-px right-px bg-muted hover:bg-muted group-hover/chip:opacity-100 pointer-coarse:relative pointer-coarse:inset-auto"
                          />
                        </span>
                      ))}
                      {value.length === 0 && <span className="text-muted-foreground">[]</span>}
                    </div>
                  ) : (
                    <Input
                      id={fieldId}
                      className="h-7 rounded-sm border-0 bg-transparent p-0 focus-visible:ring-1 focus-visible:ring-focus-ring md:text-xs pointer-coarse:text-base"
                      value={
                        draftScalars[key] !== undefined
                          ? draftScalars[key]
                          : formatFrontmatterValue(value)
                      }
                      onFocus={() => {
                        setDraftScalars((prev) => ({
                          ...prev,
                          [key]: formatFrontmatterValue(value)
                        }))
                      }}
                      onChange={(event) => {
                        const nextText = event.target.value
                        setDraftScalars((prev) => ({ ...prev, [key]: nextText }))
                      }}
                      onBlur={() => commitScalar(key)}
                      onKeyDown={(event) => {
                        if (event.key === 'Enter') {
                          event.currentTarget.blur()
                        }
                      }}
                    />
                  )}
                </div>
                <RemoveButton
                  label={`Remove ${key}`}
                  onClick={() => removeKey(key)}
                  className="mt-1 group-hover/row:opacity-100 pointer-coarse:mt-2"
                />
              </div>
            )
          })}

          {adding ? (
            <div className="flex flex-col gap-1 px-2 pt-1">
              <div className="flex items-center gap-2">
                <Input
                  className="h-7 rounded-md px-2 py-0 md:text-xs pointer-coarse:text-base"
                  placeholder="Property key"
                  aria-label="Property key"
                  value={draftKey}
                  autoFocus
                  aria-invalid={draftError !== null}
                  onChange={(event) => {
                    setDraftKey(event.target.value)
                    setDraftError(null)
                  }}
                  onKeyDown={(event) => {
                    if (event.key === 'Enter') {
                      event.preventDefault()
                      commitAdd()
                    }
                    if (event.key === 'Escape') {
                      event.preventDefault()
                      cancelAdd()
                    }
                  }}
                />
                <Button type="button" size="xs" className="pointer-coarse:h-11" onClick={commitAdd}>
                  Add
                </Button>
                <Button
                  type="button"
                  size="xs"
                  variant="ghost"
                  className="pointer-coarse:h-11"
                  onClick={cancelAdd}
                >
                  Cancel
                </Button>
              </div>
              {draftError && <p className="text-xs text-destructive">{draftError}</p>}
            </div>
          ) : (
            <Button
              type="button"
              variant="ghost"
              size="xs"
              className="text-muted-foreground pointer-coarse:h-11"
              onClick={() => setAdding(true)}
            >
              <Plus className="size-3.5" />
              Add property
            </Button>
          )}
        </div>
      </CollapseExpandMotion>
    </section>
  )
}
