import { codeBlockOptions } from '@blocknote/code-block'
import { createCodeBlockSpec } from '@blocknote/core'
import { createRoot } from 'react-dom/client'
import { CopyAction } from '@/components/ui/copy-action'
import { TooltipProvider } from '@/components/ui/tooltip'

const base = createCodeBlockSpec(codeBlockOptions)

/** BlockNote's code block, with Copy beside its language menu. */
export const codeBlockSpec: typeof base = {
  ...base,
  implementation: {
    ...base.implementation,
    render(block, editor) {
      const view = base.implementation.render.call(this, block, editor)
      const code = view.contentDOM
      const header = view.dom instanceof HTMLElement ? view.dom.querySelector(':scope > div') : null
      if (!code || !header) return view

      const slot = document.createElement('span')
      header.append(slot)
      const root = createRoot(slot)
      root.render(
        <TooltipProvider>
          <CopyAction text={() => code.textContent ?? ''} />
        </TooltipProvider>
      )
      return {
        ...view,
        // Without this ProseMirror reads the button's own redraws as edits to the document.
        ignoreMutation: (mutation) =>
          mutation.type !== 'selection' && header.contains(mutation.target),
        destroy: () => {
          view.destroy?.()
          // React refuses to unmount a root while it renders, and a file switch gets here from one.
          queueMicrotask(() => root.unmount())
        }
      }
    }
  }
}
