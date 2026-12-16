import { MATRIX_PROMPTS, SUGGEST_REPLY, SUGGESTION } from '../agent/matrix-agent'
import type { Surface } from '../types'
import {
  CHAT_SETTLED,
  click,
  css,
  DASHBOARD,
  gone,
  label,
  openChat,
  press,
  see,
  step,
  type,
  wait
} from './dsl'

const composer = click(css('[contenteditable="true"], textarea'))

export const COMPOSER: Surface[] = [
  {
    id: 'composer.mention',
    area: 'composer',
    title: 'Mention menu (@)',
    source: { journey: 'starter' },
    steps: [
      DASHBOARD,
      step('b-menu', [composer, type('@')], see('Conversations', 'Files and folders in alpha'))
    ]
  },
  {
    id: 'composer.slash',
    area: 'composer',
    title: 'Slash command menu (/)',
    source: { journey: 'starter' },
    steps: [DASHBOARD, step('b-menu', [composer, type('/')], see('Skills', '/matrix-review'))]
  },
  {
    id: 'composer.history',
    area: 'composer',
    title: 'Prompt history',
    source: { journey: 'starter' },
    steps: [
      DASHBOARD,
      step('b-open', [openChat, wait(1500)], CHAT_SETTLED),
      step(
        'c-recall',
        [click(css('[contenteditable="true"], textarea')), press('ArrowUp')],
        see('History 1/')
      )
    ]
  },
  {
    id: 'composer.suggestion',
    area: 'composer',
    title: 'Prompt suggestion (Tab to use)',
    source: { journey: 'starter' },
    steps: [
      DASHBOARD,
      step('b-open', [openChat, wait(1500)], CHAT_SETTLED),
      step(
        'c-offered',
        [composer, type(MATRIX_PROMPTS.suggest), press('Enter'), wait(4000)],
        see(SUGGEST_REPLY, SUGGESTION, 'to use suggestion')
      ),
      step(
        'd-filled',
        [composer, press('Tab'), wait(500)],
        [...see(SUGGESTION), gone('to use suggestion')]
      )
    ]
  },
  {
    id: 'composer.add-menu',
    area: 'composer',
    title: 'Add to chat menu',
    source: { overlay: ['components/chat/composer/ComposerAddMenu.tsx'] },
    steps: [
      DASHBOARD,
      step('b-menu', [click(label('Add to chat'))], see('Add files or photos', 'Slash commands')),
      step(
        'c-tools',
        [wait(1500), press('End'), press('ArrowRight')],
        see('Computer Use', 'Orchestrate')
      )
    ]
  },
  {
    id: 'composer.connectors',
    area: 'composer',
    title: 'Connectors menu',
    source: { overlay: ['components/chat/composer/ComposerFoot.tsx'] },
    steps: [
      DASHBOARD,
      step('b-menu', [click(label('Connectors, 0 on'))], see('MCP servers', 'Manage MCP servers'))
    ]
  }
]
