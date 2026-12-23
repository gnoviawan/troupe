import type { Surface } from '../types'
import { resetAlpha } from '../world'
import { click, css, DASHBOARD, gone, label, press, see, step, txt, type, wait } from './dsl'
import { openExplorer } from './explorer'

const OPEN_APP = [
  DASHBOARD,
  step('b-tree', [openExplorer, click(txt('src'))], see('app.ts')),
  step('c-open', [click(txt('app.ts'))], see('export function greet'))
]
const OPEN_GUIDE = [
  DASHBOARD,
  step('b-tree', [openExplorer, click(txt('docs'))], see('guide.md')),
  step('c-open', [click(txt('guide.md'))], see('Alpha guide', 'Setup'))
]

export const EDITOR: Surface[] = [
  {
    id: 'editor.code',
    area: 'editor',
    title: 'Code editor on a TypeScript file',
    source: { screen: 'pane', name: 'editor' },
    steps: OPEN_APP
  },
  {
    id: 'editor.fold',
    area: 'editor',
    title: 'Code folding',
    source: { journey: 'starter' },
    steps: [
      DASHBOARD,
      step('b-tree', [openExplorer], see('fold.ts')),
      step('c-open', [click(txt('fold.ts')), wait(600)], see('export function greet')),
      step('d-fold', [click(txt('⌄')), wait(400)], [...see('…'), gone('Hello')])
    ]
  },
  {
    id: 'editor.svg',
    area: 'editor',
    title: 'SVG preview',
    source: { journey: 'starter' },
    steps: [
      DASHBOARD,
      step('b-tree', [openExplorer], see('logo.svg')),
      step('c-preview', [click(txt('logo.svg')), wait(1500)], see('Preview', 'Source'))
    ]
  },
  {
    id: 'editor.markdown',
    area: 'editor',
    title: 'Markdown editor',
    source: { journey: 'starter' },
    steps: [
      ...OPEN_GUIDE,
      step('d-full', [click(label('Full width')), wait(400)], see('Alpha guide')),
      // The host keeps the setting, so the next client starts boxed again.
      step('e-boxed', [click(label('Full width')), wait(1000)], see('Alpha guide'))
    ]
  },
  {
    id: 'editor.frontmatter',
    area: 'editor',
    title: 'Markdown front matter properties',
    source: { journey: 'starter' },
    steps: [
      DASHBOARD,
      step('b-tree', [openExplorer, click(txt('docs'))], see('meta.md')),
      step('c-open', [click(txt('meta.md'))], [...see('Properties'), gone('Add property')]),
      step(
        'c-unfold',
        [click(txt('Properties')), wait(400)],
        see('title', 'status', 'Add property')
      ),
      step(
        'd-empty',
        [click(label('Add property')), click(label('Add'))],
        see('Key cannot be empty')
      ),
      step('e-remove', [click(label('Remove status'))], [gone('status')])
    ]
  },
  {
    id: 'editor.go-to-line',
    area: 'editor',
    title: 'Go to line',
    source: { overlay: ['components/editor/find/GoToLineWidget.tsx'] },
    steps: [
      ...OPEN_APP,
      step('d-widget', [click(css('.cm-content')), press('ctrl-g')], see('Line or line:column'))
    ]
  },
  {
    id: 'editor.outline-depth',
    area: 'editor',
    title: 'Outline heading depth menu',
    source: { overlay: ['components/editor/outline/OutlineDepthMenu.tsx'] },
    steps: [
      ...OPEN_GUIDE,
      step('d-wide', [click(label('Close panel'))], see('On this page')),
      step('e-menu', [click(css('button[title="Outline depth"]'))], see('Show headings down to'))
    ]
  },
  {
    id: 'editor.unsaved-close',
    area: 'editor',
    title: 'Unsaved changes on close',
    source: { overlay: ['layouts/workspace-layout/WorkspaceCloseDialogs.tsx'] },
    prepare: resetAlpha,
    steps: [
      ...OPEN_APP,
      step('d-edit', [click(css('.cm-content')), type('x')], []),
      step('e-confirm', [click(label('Close tab'))], see('Unsaved Changes'))
    ]
  },
  {
    id: 'editor.app-close',
    area: 'editor',
    title: 'Unsaved changes on app close',
    source: { overlay: ['layouts/workspace-layout/WorkspaceCloseDialogs.tsx'] },
    reference: 'tauri',
    blocked:
      'opens only when the desktop window is closed with unsaved files; the web client has no window to close',
    steps: []
  }
]
