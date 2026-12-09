import type { Surface } from '../types'
import { resetAlpha } from '../world'
import { click, css, DASHBOARD, gone, label, rclick, see, step, txt, type, wait } from './dsl'

export const openExplorer = click(label('Explorer'))
const TREE = step('b-tree', [openExplorer], see('README.md'))

export const EXPLORER: Surface[] = [
  {
    id: 'explorer.tree',
    area: 'explorer',
    title: 'File tree',
    source: { screen: 'side-panel', name: 'explorer' },
    steps: [DASHBOARD, step('b-tree', [openExplorer], see('src', 'docs', 'README.md', 'notes.txt'))]
  },
  {
    id: 'explorer.expand',
    area: 'explorer',
    title: 'Expand a folder',
    source: { journey: 'starter' },
    steps: [
      DASHBOARD,
      step('b-tree', [openExplorer], see('src')),
      step('c-expanded', [click(txt('src'))], see('app.ts', 'utils.ts'))
    ]
  },
  {
    id: 'explorer.context-menu',
    area: 'explorer',
    title: 'File context menu',
    source: { overlay: ['components/file-explorer/FileTreeContextMenu.tsx'] },
    steps: [DASHBOARD, TREE, step('c-menu', [rclick(txt('README.md'))], see('Rename', 'Delete'))]
  },
  {
    id: 'explorer.delete-confirm',
    area: 'explorer',
    title: 'Delete file confirm',
    source: { overlay: ['components/file-explorer/FileExplorer.tsx'] },
    prepare: resetAlpha,
    steps: [
      DASHBOARD,
      TREE,
      step('c-menu', [rclick(txt('README.md'))], see('Delete')),
      step(
        'd-confirm',
        [click(css('[role="menuitem"]:has-text("Delete")'))],
        see('Delete file', 'This cannot be undone.')
      )
    ]
  },
  {
    id: 'explorer.more-menu',
    area: 'explorer',
    title: 'Explorer more-actions menu',
    source: { overlay: ['components/file-explorer/explorer-header.tsx'] },
    steps: [
      DASHBOARD,
      TREE,
      step('c-menu', [click(label('More explorer actions'))], see('Refresh'))
    ]
  },
  {
    id: 'explorer.inline-name',
    area: 'explorer',
    title: 'Inline new file cancels when focus leaves',
    source: { journey: 'starter' },
    steps: [
      DASHBOARD,
      TREE,
      // The name is a text field. Rune's web mirror skips inputs, so the placeholder
      // is not a check; the frames show the field. Focus moves to the search field,
      // which does not open the file.
      step('c-field', [click(label('New File'))]),
      step(
        'd-blur',
        [click(css('input[aria-label="Search files and content"]')), wait(400)],
        [gone('File name...')]
      )
    ]
  },
  {
    id: 'explorer.create-during-search',
    area: 'explorer',
    title: 'New file stays visible while search hides the tree',
    source: { journey: 'starter' },
    steps: [
      DASHBOARD,
      TREE,
      step(
        'c-search',
        [click(css('input[aria-label="Search files and content"]')), type('zzqq'), wait(1500)],
        [gone('README.md')]
      ),
      // Same input-mirror limit as explorer.inline-name: the frame shows the field.
      step('d-create', [click(label('New File'))], [gone('README.md')])
    ]
  }
]
