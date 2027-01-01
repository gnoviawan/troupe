import type { Surface } from '../types'
import { ensureProject, seedQuickChat } from '../world'
import {
  AGENT_PICKED,
  CHAT_TITLE,
  click,
  css,
  DASHBOARD,
  gone,
  hover,
  id,
  label,
  press,
  rclick,
  see,
  step,
  txt,
  type
} from './dsl'

const betaMenu = rclick(id('project-item-matrix-beta'))
const collapse = click(label('Expand or collapse projects'))
const addMenu = click(label('Add project or folder group'))
const viewMenu = click(label('View options'))
const switchWorktree = [
  rclick(id('project-item-matrix-alpha')),
  click(txt('Switch worktree', false))
]
const NO_GROUP =
  'needs a project group, which the seeded world does not hold (seeding groups is a follow-up)'

const POP_OUT = {
  id: 'rail.pop-out',
  area: 'rail',
  title: 'Open a chat in its own window',
  source: { journey: 'thread-window' },
  steps: [
    DASHBOARD,
    step(
      'b-menu',
      [
        hover(txt(CHAT_TITLE, false)),
        click(label('More actions for How does the web client decide which routes rend…'))
      ],
      see('Open in new window', 'Copy chat ID')
    )
  ]
} satisfies Surface

export const RAIL: Surface[] = [
  POP_OUT,
  {
    id: 'rail.project-list',
    area: 'rail',
    title: 'Project list and switching',
    source: { journey: 'starter' },
    roi: '[data-testid="shell-rail"]',
    steps: [
      step(
        'a-dashboard',
        [],
        [...see('alpha', 'beta', 'gamma', 'delta', 'What should we do in alpha?'), AGENT_PICKED]
      ),
      step(
        'b-switch-beta',
        [click(id('project-item-matrix-beta'))],
        [...see('What should we do in beta?'), AGENT_PICKED]
      )
    ]
  },
  {
    id: 'rail.project-menu',
    area: 'rail',
    title: 'Project context menu',
    source: { overlay: ['components/sidebar/project-context-menu.tsx'] },
    roi: '[role="menu"]',
    steps: [DASHBOARD, step('b-menu', [betaMenu], see('Rename', 'Change color', 'Move to group'))]
  },
  {
    id: 'rail.archived-project-menu',
    area: 'rail',
    title: 'Archived project context menu',
    source: { overlay: ['components/sidebar/project-context-menu.tsx'] },
    blocked: 'needs an archived project, which the seeded world does not hold',
    steps: []
  },
  {
    id: 'rail.project-colour',
    area: 'rail',
    title: 'Project colour picker',
    source: { journey: 'starter' },
    prepare: (world) => ensureProject(world, 'beta'),
    steps: [
      DASHBOARD,
      step('b-picker', [betaMenu, click(txt('Change color'))], see('Select Color'))
    ]
  },
  {
    id: 'rail.project-settings',
    area: 'settings',
    title: 'Project settings: General',
    source: { screen: 'settings', name: 'project:general' },
    steps: [
      DASHBOARD,
      step(
        'b-settings',
        [betaMenu, click(label('Settings', 'menuitem'))],
        see('Basic project identification and location.')
      )
    ]
  },
  {
    id: 'rail.delete-project',
    area: 'rail',
    title: 'Delete project confirm',
    source: { overlay: ['components/sidebar/rail-dialogs.tsx'] },
    steps: [
      DASHBOARD,
      step(
        'b-confirm',
        [betaMenu, click(label('Delete', 'menuitem'))],
        see('Delete project', 'Delete "beta"?')
      )
    ]
  },
  {
    id: 'rail.delete-group',
    area: 'rail',
    title: 'Delete group confirm',
    source: { overlay: ['components/sidebar/rail-dialogs.tsx'] },
    blocked: NO_GROUP,
    steps: []
  },
  {
    id: 'rail.group-menu',
    area: 'rail',
    title: 'Group context menu',
    source: { overlay: ['components/sidebar/group-context-menu.tsx'] },
    blocked: NO_GROUP,
    steps: []
  },
  {
    id: 'rail.view-menu',
    area: 'rail',
    title: 'View options menu (sorts, Show only, folds, Mark all as read, Reset)',
    source: { overlay: ['components/sidebar/rail-view-menu.tsx'] },
    roi: '[role="menu"]',
    steps: [
      DASHBOARD,
      step(
        'b-menu',
        [viewMenu],
        see('Sort projects', 'Sort chats', 'Show only', 'Collapse all', 'Reset to defaults')
      ),
      step('c-sort-projects', [hover(txt('Sort projects', false))], see('Manual', 'Name'))
    ]
  },
  {
    id: 'rail.view-filtered-empty',
    area: 'rail',
    title: 'Show only with no match: the empty state and Show all',
    source: { journey: 'rail-view-options' },
    roi: '[data-testid="shell-rail"]',
    steps: [
      DASHBOARD,
      step(
        'b-running',
        [viewMenu, hover(txt('Show only', false)), click(txt('Running', false))],
        see('Nothing running', 'Show all')
      ),
      // Show only is shared on the host: put it back for the surfaces after this one.
      step('c-show-all', [click(txt('Show all', false))], gone('Nothing running'))
    ]
  },
  {
    id: 'rail.new-project',
    area: 'rail',
    title: 'Add project menu and new project modal',
    source: { overlay: ['components/sidebar/add-project-menu.tsx'] },
    steps: [
      DASHBOARD,
      step('b-menu', [addMenu], see('New project')),
      step(
        'c-modal',
        [click(txt('New project', false))],
        see('Create new project', 'Root directory')
      )
    ]
  },
  {
    id: 'rail.new-project-modal',
    area: 'rail',
    title: 'New project modal',
    source: { overlay: ['components/NewProjectModal.tsx'] },
    steps: [
      DASHBOARD,
      step('b-modal', [addMenu, click(id('header-new-project'))], see('Create new project'))
    ]
  },
  {
    id: 'rail.directory-picker',
    area: 'rail',
    title: 'Directory picker (web Browse)',
    source: { overlay: ['components/DirectoryPicker.tsx'] },
    steps: [
      DASHBOARD,
      step('b-modal', [addMenu, click(id('header-new-project'))], see('Create new project')),
      step('c-picker', [click(txt('Browse'))], see('Select'))
    ]
  },
  {
    id: 'rail.new-group',
    area: 'rail',
    title: 'New group modal',
    source: { overlay: ['components/NewGroupModal.tsx'] },
    steps: [
      DASHBOARD,
      step('b-modal', [addMenu, click(id('header-new-group'))], see('Create new group'))
    ]
  },
  {
    id: 'rail.new-worktree',
    area: 'rail',
    title: 'New worktree modal',
    source: { overlay: ['components/NewWorktreeModal.tsx'] },
    steps: [
      DASHBOARD,
      step(
        'b-modal',
        [rclick(id('project-item-matrix-alpha')), click(txt('New worktree', false))],
        see('New Worktree', 'Path Preview')
      )
    ]
  },
  {
    id: 'rail.project-busy',
    area: 'rail',
    title: 'Project busy confirm',
    source: { overlay: ['components/ProjectBusyDialog.tsx'] },
    blocked: 'opens only when the host refuses a delete or archive because a process is running',
    steps: []
  },
  {
    id: 'rail.chat-menu',
    area: 'rail',
    title: 'Chat row menu',
    source: { overlay: ['components/shell/rail/rail-chat-menu.tsx'] },
    steps: [
      DASHBOARD,
      step(
        'b-menu',
        [click(css('button[aria-label^="More actions for How does"]'))],
        see('Copy chat ID', 'Delete chat')
      )
    ]
  },
  {
    id: 'rail.chat-folder-menu',
    area: 'rail',
    title: 'Chat folder row and its menu',
    source: { overlay: ['components/shell/rail/rail-chat-folders.tsx'] },
    steps: [
      DASHBOARD,
      step(
        'b-folder',
        [
          rclick(id('project-item-matrix-alpha')),
          click(txt('New chat folder', false)),
          type('Specs'),
          press('Enter')
        ],
        see('Specs')
      ),
      step(
        'b-menu',
        [click(label('More actions for folder Specs'))],
        see('Rename', 'Delete folder')
      )
    ]
  },
  {
    id: 'rail.keyboard',
    area: 'rail',
    title: 'Rail row keys: Up and Down between rows, P pins, E archives',
    source: { journey: 'starter' },
    roi: '[data-testid="shell-rail"]',
    steps: [
      DASHBOARD,
      // A click on the seeded chat's row opens it and leaves the row focused.
      step(
        'b-chat-row',
        [click(css('[data-testid="rail-project-chats"] button[aria-label^="How does the web"]'))],
        see('Where else is the chat route parsed?')
      ),
      // Up goes to alpha's row, Down comes back to the chat (the focus ring shows where).
      step('c-up', [press('ArrowUp')]),
      step('d-down', [press('ArrowDown')]),
      // The pin shows as the row's pin mark (its name says "pinned", which no check reads).
      step('e-pin', [press('p')]),
      step('f-archive', [press('e')], see('Archived (1)'))
    ]
  },
  {
    id: 'rail.section-fold',
    area: 'rail',
    title: 'Fold the Projects and Quick chats sections from their headers',
    source: { journey: 'starter' },
    roi: '[data-testid="shell-rail"]',
    steps: [
      DASHBOARD,
      // Folded, the header keeps its project count; the rows are gone.
      step('b-fold-projects', [click(label('Projects', 'button'))], [gone('gamma'), ...see('4')]),
      step('c-fold-quick-chats', [click(label('Quick chats', 'button'))]),
      step('d-unfold-projects', [click(label('Projects', 'button'))], see('gamma'))
    ]
  },
  {
    id: 'rail.collapse-sections',
    area: 'rail',
    title: 'Collapse all sections from the footer, then show them again',
    source: { journey: 'starter' },
    roi: '[data-testid="shell-rail"]',
    steps: [
      DASHBOARD,
      step(
        'b-collapse-all',
        [click(label('Collapse all sections', 'button'))],
        [gone('gamma'), ...see('4')]
      ),
      step('c-show-again', [click(label('Show sections again', 'button'))], see('gamma'))
    ]
  },
  {
    id: 'rail.collapse',
    area: 'rail',
    title: 'Collapse the rail',
    source: { journey: 'starter' },
    steps: [DASHBOARD, step('b-collapsed', [collapse], [gone('Automations')])]
  },
  {
    id: 'rail.project-card',
    area: 'rail',
    title: 'Project card on hover (collapsed rail)',
    source: { overlay: ['components/sidebar/project-icon-item.tsx'] },
    steps: [
      DASHBOARD,
      step('b-collapsed', [collapse], [gone('Automations')]),
      step(
        'c-card',
        [hover(label('Project: beta'))],
        [{ text: 'beta', within: 'rail-project-card' }]
      )
    ]
  },
  {
    id: 'rail.chat-peek',
    area: 'rail',
    title: 'Collapsed-rail chat peek',
    source: { overlay: ['components/shell/rail/RailProjectChats.tsx'] },
    steps: [
      DASHBOARD,
      step('b-collapsed', [collapse], [gone('Automations')]),
      step(
        'c-peek',
        [hover(css('[data-testid="rail-project-chats"] button'))],
        [{ text: 'How does the web client', within: 'rail-chat-peek' }]
      )
    ]
  },
  {
    id: 'rail.quick-chats-peek',
    area: 'rail',
    title: 'Quick chats peek',
    source: { overlay: ['components/shell/rail/rail-unassigned-chats.tsx'] },
    prepare: seedQuickChat,
    steps: [
      DASHBOARD,
      step('b-collapsed', [collapse], [gone('Automations')]),
      step(
        'c-peek',
        [hover(css('ul[aria-label="Quick chats"] button'))],
        [{ text: 'How does the web client', within: 'quick-chats-group-peek' }]
      )
    ]
  },
  {
    id: 'rail.quick-chat-delete',
    area: 'rail',
    title: 'Delete quick chat confirm',
    source: { overlay: ['components/shell/rail/rail-unassigned-chats.tsx'] },
    prepare: seedQuickChat,
    steps: [
      DASHBOARD,
      step(
        'b-menu',
        [click(css('ul[aria-label="Quick chats"] button[aria-label^="More actions for"]'))],
        see('Delete chat')
      ),
      step('c-confirm', [click(txt('Delete chat'))], see('Delete quick chat', 'Cancel'))
    ]
  },
  {
    id: 'rail.worktree-switcher',
    area: 'rail',
    title: 'Worktree switcher popover',
    source: { overlay: ['components/shell/rail/worktree-switcher.tsx'] },
    steps: [DASHBOARD, step('b-popover', switchWorktree, see('Search or create a worktree'))]
  },
  {
    id: 'rail.worktree-row-menu',
    area: 'rail',
    title: 'Worktree row context menu',
    source: { overlay: ['components/shell/rail/worktree-switcher.tsx'] },
    steps: [
      DASHBOARD,
      step('b-popover', switchWorktree, see('Search or create a worktree')),
      step(
        'c-menu',
        [rclick(css('[role="listbox"][aria-label="Working copies"] > *'))],
        see('Open terminal here')
      )
    ]
  }
]
