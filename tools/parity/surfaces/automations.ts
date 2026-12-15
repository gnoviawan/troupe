import type { Surface } from '../types'
import { AUTOMATION_NAME, MCP_AUTOMATION_NAME, seedAutomation, seedMcpAutomation } from '../world'
import { click, css, DASHBOARD, label, press, see, step, txt, type } from './dsl'

const LIST = step(
  'b-list',
  [click(label('Open automations'))],
  see(AUTOMATION_NAME, 'Needs approval')
)
const DETAIL = step('c-detail', [click(txt(AUTOMATION_NAME))], see('Approve and arm', 'Secrets'))
const EDITOR = step('d-editor', [click(txt('Edit'))], see('No unsaved changes', 'Discard'))
const INSPECTOR = step(
  'e-inspector',
  [click(css('[data-testid="rf__node-fetch"]'))],
  see('Allowed hosts', 'No issues on Fetch the feed.')
)

const automation = (
  id: string,
  title: string,
  source: Surface['source'],
  steps: Surface['steps']
): Surface => ({
  id: `automations.${id}`,
  area: 'automations',
  title,
  source,
  prepare: seedAutomation,
  steps: [DASHBOARD, LIST, ...steps]
})

export const AUTOMATIONS: Surface[] = [
  automation('list', 'Automations list', { screen: 'pane', name: 'automations' }, []),
  automation('detail', 'Automation detail', { journey: 'starter' }, [DETAIL]),
  automation(
    'delete',
    'Delete automation confirm',
    { overlay: ['components/automations/AutomationDetail.tsx'] },
    [DETAIL, step('d-confirm', [click(txt('Delete'))], see('Delete automation'))]
  ),
  automation(
    'secrets',
    'Automation secrets dialog',
    { overlay: ['components/automations/AutomationSecretsDialog.tsx'] },
    [DETAIL, step('d-dialog', [click(label('Secrets'))], see('This automation uses no secrets.'))]
  ),
  automation('editor', 'Automation canvas editor with the inspector', { journey: 'starter' }, [
    DETAIL,
    EDITOR,
    INSPECTOR
  ]),
  automation(
    'inspector-fields',
    'Trigger Once, next runs, agent limits and MCP arguments',
    { journey: 'starter' },
    [
      DETAIL,
      EDITOR,
      step(
        'e-trigger',
        [click(css('[data-testid="rf__node-trigger"]'))],
        see('Trigger', 'Runs', 'When you run it')
      ),
      // Both clients keep the other run mode inside the Runs select. Clicking
      // the current value opens it.
      step(
        'f-schedule',
        [click(txt('When you run it')), click(txt('On a schedule'))],
        see('Cron', 'Next runs')
      ),
      step('g-once', [click(txt('Cron')), click(txt('Once'))], see('Run at')),
      step(
        'h-agent',
        [click(label('Add a step')), click(txt('Agent'))],
        see('Timeout', 'Max attempts')
      ),
      step(
        'i-mcp',
        [click(label('Add a step')), click(txt('MCP tool'))],
        see('Arguments', 'Add argument')
      )
    ]
  ),
  automation(
    'discard',
    'Discard unsaved automation changes confirm',
    { overlay: ['components/automations/canvas/AutomationEditor.tsx'] },
    [
      DETAIL,
      EDITOR,
      INSPECTOR,
      step(
        'f-edit',
        [click(css('input[value="Fetch the feed"]')), type(' now'), press('enter')],
        see('1 unsaved change')
      ),
      step('g-confirm', [click(label('Close the editor'))], see('Discard unsaved changes'))
    ]
  ),
  automation(
    'template-suggestions',
    'Template field suggestions',
    { overlay: ['components/automations/canvas/inspector/fields.tsx'] },
    [
      DETAIL,
      EDITOR,
      INSPECTOR,
      step(
        'f-suggest',
        [click(css('input[value="https://example.invalid/feed.json"]')), type('{{')],
        see('trigger')
      )
    ]
  ),
  {
    id: 'automations.picker',
    area: 'automations',
    title: 'Inspector picker field',
    source: { overlay: ['components/automations/canvas/inspector/fields.tsx'] },
    prepare: seedMcpAutomation,
    steps: [
      DASHBOARD,
      step(
        'b-list',
        [click(label('Open automations'))],
        see(MCP_AUTOMATION_NAME, 'Needs approval')
      ),
      step('c-detail', [click(txt(MCP_AUTOMATION_NAME))], see('Approve and arm', 'Secrets')),
      EDITOR,
      step(
        'e-inspector',
        [click(css('[data-testid="rf__node-lookup"]'))],
        see('Tool', 'Pick a tool')
      ),
      step('f-picker', [click(txt('Pick a tool'))], see('search_docs', 'Search the matrix docs.'))
    ]
  },
  automation(
    'add-node',
    'Add a step menu',
    { overlay: ['components/automations/canvas/palette/AddNodeMenu.tsx'] },
    [
      DETAIL,
      EDITOR,
      step('e-menu', [click(label('Add a step'))], see('Actions', 'Logic', 'Data')),
      step('f-search', [type('zzz')], see('No step matches.'))
    ]
  ),
  {
    id: 'automations.add-node-sheet',
    area: 'automations',
    title: 'Add a step sheet (phone)',
    source: { overlay: ['components/automations/canvas/palette/AddNodeMenu.tsx'] },
    profile: 'phone',
    prepare: seedAutomation,
    steps: [
      DASHBOARD,
      step(
        'b-list',
        [click(label('Open menu')), click(label('Automations'))],
        see(AUTOMATION_NAME, 'Needs approval')
      ),
      step('c-detail', [click(txt(AUTOMATION_NAME))], see('Approve and arm', 'Secrets')),
      step('d-editor', [click(txt('Edit'))], see('No unsaved changes')),
      step('e-sheet', [click(label('Add a step'))], see('Add a step', 'Actions', 'Logic'))
    ]
  }
]
