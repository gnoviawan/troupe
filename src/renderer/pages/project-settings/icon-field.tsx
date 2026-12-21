import { useRef, useState } from 'react'
import { ProjectIcon } from '@/components/ProjectIcon'
import { Button } from '@/components/ui/button'
import { logFrontendError } from '@/lib/log-api'
import { setProjectCustomIcon } from '@/lib/project-custom-icons'
import { CUSTOM_ICON_ACCEPT, customIconDataUri } from '@/lib/project-icon-image'
import type { Project } from '@/types/project'

export interface ProjectIconFieldProps {
  projectId: string
  /** The draft name and color, so the preview follows the form. */
  name: string
  color: Project['color']
  icon: Project['icon']
  /** Element id of the inline error, for the row's `aria-describedby`. */
  errorId: string
}

/**
 * Project settings → Icon: a 40 px preview (the same `ProjectIcon` the Rail
 * draws), Upload image… (Change… once a custom icon is set) and Reset to
 * default. The icon applies at once on every device (a shared host key), not
 * through the page's Save bar: picking a file is the confirmation.
 */
export function ProjectIconField({
  projectId,
  name,
  color,
  icon,
  errorId
}: ProjectIconFieldProps): React.JSX.Element {
  const inputRef = useRef<HTMLInputElement>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const isCustom = icon?.source === 'custom'

  const upload = async (file: File): Promise<void> => {
    setBusy(true)
    setError(null)
    try {
      const dataUri = await customIconDataUri(file)
      const failed = await setProjectCustomIcon(projectId, {
        dataUri,
        mime: 'image/png',
        source: 'custom'
      })
      setError(failed)
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err)
      void logFrontendError({
        level: 'info',
        source: 'ProjectIconField',
        message: `custom icon for project ${projectId} refused: ${message}`
      })
      setError(message)
    } finally {
      setBusy(false)
    }
  }

  const reset = async (): Promise<void> => {
    setBusy(true)
    setError(null)
    setError(await setProjectCustomIcon(projectId, null))
    setBusy(false)
  }

  return (
    // At least the 15rem of the fields above, growing to fit Reset to default;
    // the buttons wrap rather than run past the card when the row is narrow.
    <div
      data-testid="project-icon-field"
      className="flex min-w-0 flex-col items-end gap-1.5 @[35rem]:min-w-60 @[35rem]:items-start"
    >
      <div
        data-testid="project-icon-actions"
        className="flex min-w-0 flex-wrap items-center justify-end gap-2 @[35rem]:justify-start"
      >
        <ProjectIcon project={{ name, color, icon }} size={40} />
        <input
          ref={inputRef}
          type="file"
          accept={CUSTOM_ICON_ACCEPT}
          className="hidden"
          tabIndex={-1}
          aria-hidden="true"
          data-testid="project-icon-input"
          onChange={(event) => {
            const file = event.target.files?.[0]
            // Clear so picking the same file again fires `change`.
            event.target.value = ''
            if (file) void upload(file)
          }}
        />
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="h-8 pointer-coarse:h-11"
          disabled={busy}
          onClick={() => inputRef.current?.click()}
        >
          {isCustom ? 'Change…' : 'Upload image…'}
        </Button>
        {isCustom && (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="h-8 pointer-coarse:h-11"
            disabled={busy}
            onClick={() => void reset()}
          >
            Reset to default
          </Button>
        )}
      </div>
      {error && (
        <p id={errorId} role="alert" className="text-xs text-destructive">
          {error}
        </p>
      )}
    </div>
  )
}
