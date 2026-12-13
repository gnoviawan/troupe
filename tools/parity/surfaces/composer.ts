import type { Surface } from '../types'
import {
  CHAT_SETTLED,
  click,
  css,
  DASHBOARD,
  label,
  openChat,
  press,
  see,
  step,
  txt,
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
    id: 'composer.add-menu',
    area: 'composer',
    title: 'Add to chat menu',
    source: { overlay: ['components/chat/composer/ComposerAddMenu.tsx'] },
    steps: [
      DASHBOARD,
      step('b-menu', [click(label('Add to chat'))], see('Add files or photos', 'Slash commands')),
      step(
        'c-tools',
        [click(txt('Troupe tools'))],
        see('Computer Use', 'Operate desktop apps in the background', 'Orchestrate')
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
