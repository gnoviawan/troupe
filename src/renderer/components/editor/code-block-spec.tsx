import { codeBlockOptions } from '@blocknote/code-block'
import { createCodeBlockSpec } from '@blocknote/core'
import { createRoot } from 'react-dom/client'
import { CopyAction } from '@/components/ui/copy-action'
import { TooltipProvider } from '@/components/ui/tooltip'
import { syntaxVariablesTheme } from '@/lib/themes/syntax-shiki'

const base = createCodeBlockSpec({
  ...codeBlockOptions,
  // BlockNote colours with the first loaded theme only, which is GitHub's dark one.
  createHighlighter: async () => {
    const highlighter = await codeBlockOptions.createHighlighter()
    const theme = syntaxVariablesTheme()
    await highlighter.loadTheme(theme)
    return { ...highlighter, getLoadedThemes: () => [theme.name] }
  }
})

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

      const menu = header.querySelector('select')
      if (menu) {
        // The word in the file, as the Rune client shows it. BlockNote selects by its own ids,
        // so `ts`, `bash` or `toml` would leave the menu blank.
        const written = new Option(block.props.language || 'text', block.props.language)
        written.hidden = true
        menu.prepend(written)
        written.selected = true
      }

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
        // Enter, Backspace and Delete on the menu or Copy are theirs, not the document's.
        stopEvent: (event: Event) => event.target instanceof Node && header.contains(event.target),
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
