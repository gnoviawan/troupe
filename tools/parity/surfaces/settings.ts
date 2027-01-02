import type { Check, Surface } from '../types'
import { CLAUDE_ACCOUNT, CODEX_ACCOUNT, ensureProject, seedAccounts } from '../world'
import { click, css, DASHBOARD, label, press, rclick, see, step, type } from './dsl'

const openPreferences = click(label('Settings'))
const page = (name: string) => click(label(name))
const PREFERENCES = step('b-preferences', [openPreferences], see('Preferences', 'Interface zoom'))

/** An App Preferences page: its nav label and a text only that page paints. */
const pref = (id: string, name: string, text: string, settled: Check[] = []): Surface => ({
  id: `settings.app-${id}`,
  area: 'settings',
  title: `App preferences: ${name}`,
  source: { screen: 'settings', name: `app:${id}` },
  steps: [DASHBOARD, PREFERENCES, step('c-page', [page(name)], [...see(text), ...settled])]
})

const AGENTS_PAGE = pref(
  'ai-agents',
  'Agents',
  'The agents Troupe can start, and how long their chats may run.'
)

const ACP_V2_FOR_CODEX = 'ACP v2 (preview) for Codex'

/** The Agents page, then the ACP v2 switch of one agent, off and on. */
const ACP_V2_SWITCH: Surface = {
  ...AGENTS_PAGE,
  steps: [
    ...AGENTS_PAGE.steps,
    step(
      'd-one-agent',
      [click(css('input[aria-label="Filter agents"]')), type('codex')],
      see('ACP v2 (preview)')
    ),
    step(
      'e-acp-v2-on',
      [click(label(ACP_V2_FOR_CODEX, 'switch'))],
      [{ switchOn: ACP_V2_FOR_CODEX }]
    )
  ]
}

const openProjectSettings = [
  rclick(css('[data-testid="project-item-matrix-beta"]')),
  click(label('Settings', 'menuitem'))
]
const PROJECT_SETTINGS = step(
  'b-settings',
  openProjectSettings,
  see('Basic project identification and location.')
)

/** A Project settings page of beta. */
const projectPage = (id: string, name: string, text: string): Surface => ({
  id: `settings.project-${id}`,
  area: 'settings',
  title: `Project settings: ${name}`,
  source: { screen: 'settings', name: `project:${id}` },
  prepare: (world) => ensureProject(world, 'beta'),
  steps: [
    DASHBOARD,
    PROJECT_SETTINGS,
    step('c-page', [click(css(`nav >> role=button[name="${name}"s]`))], see(text))
  ]
})

/** A dialog opened from an App Preferences page by a button with `trigger` as its text. */
const prefDialog = (
  id: string,
  title: string,
  file: string,
  pageName: string,
  trigger: string,
  text: string[]
): Surface => ({
  id: `settings.${id}`,
  area: 'settings',
  title,
  source: { overlay: [file] },
  steps: [
    DASHBOARD,
    PREFERENCES,
    step('c-page', [page(pageName)], see(trigger)),
    step('d-dialog', [click(css(`[role="dialog"] button:has-text("${trigger}")`))], see(...text))
  ]
})

const NO_MCP_SERVER = 'needs a configured MCP server, which the seeded world does not hold'
const NO_ANTIGRAVITY =
  'needs an Antigravity agent signed in with accounts, which the seeded world does not hold'

export const SETTINGS: Surface[] = [
  {
    id: 'settings.app',
    area: 'settings',
    title: 'App preferences: Preferences',
    source: { overlay: ['components/settings/SettingsWindow.tsx'] },
    steps: [
      DASHBOARD,
      PREFERENCES,
      // The rail's search: results with their count, then the empty state.
      step(
        'c-search',
        [click(css('input[aria-label="Search settings"]')), type('scrollback')],
        see('1 result', 'Scrollback')
      ),
      // The result opens Terminal with its closed Advanced card open and the row marked.
      step(
        'd-search-open',
        [click(css('nav button:has-text("Scrollback")'))],
        see('Lines kept in terminal history. More lines use more memory. Applies to new terminals.')
      ),
      step(
        'e-search-empty',
        [click(css('input[aria-label="Search settings"]')), type('zzqx')],
        see('No settings match "scrollbackzzqx".')
      )
    ]
  },
  pref(
    'preferences',
    'Preferences',
    'How Troupe looks, when it notifies you, where links open and how files save.',
    // Open links in and the translucent sidebar are desktop-only. Both web clients omit them.
    [
      { text: 'Open links in', gone: true },
      { text: 'Translucent sidebar', gone: true }
    ]
  ),
  pref('terminal', 'Terminal', 'How terminals draw text, and what new terminals start with.'),
  pref('terminal-profiles', 'Profiles', 'No terminal profiles'),
  ACP_V2_SWITCH,
  pref(
    'subagents',
    'Sub-agents',
    'Agents your chats can hand work to, and what each one runs with.'
  ),
  pref('skills', 'Skills', 'Skills in your home folder and in the open project.'),
  pref(
    'provider',
    'Accounts',
    'The accounts that agent chats use, and how much of each limit is used.'
  ),
  pref('mcp-servers', 'MCP servers', 'No MCP servers yet', [
    { text: 'Loading the catalog', gone: true, timeoutMs: 15_000 }
  ]),
  pref('browser', 'Browser', "Browser rules aren't available on this host."),
  pref(
    'comu',
    'Computer Use',
    'Which desktop apps agents may operate on this machine, virtual cursor settings, and OS permissions.'
  ),
  pref('privacy', 'Privacy', 'Anonymous daily ping'),
  pref('troupe-mcp', 'Troupe MCP', 'Let other AI apps use Troupe'),
  pref('experimental', 'Experimental', 'Early clients and features to try on this device.'),
  {
    ...pref('shortcuts', 'Keyboard shortcuts', 'Reset all'),
    steps: [
      ...pref('shortcuts', 'Keyboard shortcuts', 'Reset all').steps,
      step(
        'd-filter-empty',
        [click(css('input[aria-label="Filter shortcuts"]')), type('zzqx')],
        see('No shortcuts match "zzqx".')
      ),
      step(
        'e-filter-cleared',
        [click(css('button:has-text("Clear filter")'))],
        see('Show or hide projects')
      ),
      // F2 belongs to Rename file: the row holds it under a conflict notice.
      step(
        'f-conflict',
        [click(css('[aria-label="Record Show or hide projects shortcut"]')), press('F2')],
        see(
          'Conflicts with "Rename file". Both commands keep these keys if you use it anyway.',
          'Use anyway'
        )
      ),
      step('g-use-anyway', [click(css('button:has-text("Use anyway")'))], see('Default'))
    ]
  },
  // Run this scenario with TROUPE_REMOTE_POLICY=off and =view-only; the
  // seeded server inherits the policy and both clients must paint its literal notice.
  pref('about', 'About', 'This Troupe server, logs for bug reports, and a full reset.', [
    // Check for updates automatically is the desktop About page. The web client has no updater.
    { text: 'Check for updates automatically', gone: true },
    ...(process.env.TROUPE_REMOTE_POLICY === 'off'
      ? see('Turned off by your administrator')
      : process.env.TROUPE_REMOTE_POLICY === 'view-only'
        ? see('Limited to view-only by your administrator')
        : [])
  ]),
  {
    id: 'settings.about-export-log',
    area: 'settings',
    title: 'About: Export log menu',
    source: { overlay: ['pages/app-preferences/about-section.tsx'] },
    reference: 'tauri',
    blocked: 'Export (Save as…, Save to Downloads) is drawn only in the desktop app',
    steps: []
  },
  {
    id: 'settings.app-updates',
    area: 'settings',
    title: 'App preferences: About, Updates',
    source: { journey: 'about-updates' },
    reference: 'tauri',
    blocked:
      'the version card and Updates are desktop-only (the web client updates with its server)',
    steps: []
  },
  projectPage('shell', 'Shell', 'The shell new terminals in this project open with.'),
  projectPage(
    'env-vars',
    'Environment variables',
    'Secrets and config injected into your shell session.'
  ),
  projectPage(
    'symlinks',
    'Worktree symlinks',
    'Directories to symlink from the project root into worktrees'
  ),
  projectPage('provider', 'Accounts', "Choose the account that this project's agent chats use."),
  projectPage(
    'browser',
    'Browser',
    'Which sites agents may browse in this project without asking.'
  ),
  projectPage(
    'comu',
    'Computer Use',
    'Which desktop apps agents may operate in this project without asking.'
  ),
  {
    id: 'settings.project-unsaved',
    area: 'settings',
    title: 'Project settings unsaved changes confirm',
    source: { overlay: ['pages/ProjectSettings.tsx'] },
    prepare: (world) => ensureProject(world, 'beta'),
    steps: [
      DASHBOARD,
      PROJECT_SETTINGS,
      step('c-edit', [click(css('input[value="beta"]')), type('x')], see('Save')),
      step('d-confirm', [press('escape')], see('Unsaved changes'))
    ]
  },
  prefDialog(
    'reset-all',
    'Reset all settings confirm',
    'pages/AppPreferences.tsx',
    'About',
    'Reset settings',
    ['Reset all settings?']
  ),
  prefDialog(
    'reset-shortcuts',
    'Reset all shortcuts confirm',
    'pages/AppPreferences.tsx',
    'Keyboard shortcuts',
    'Reset all',
    ['Reset all shortcuts?']
  ),
  prefDialog(
    'terminal-profile',
    'New terminal profile dialog',
    'pages/app-preferences/terminal-profiles-section.tsx',
    'Profiles',
    'Add profile',
    ['New profile']
  ),
  prefDialog(
    'custom-agent',
    'Add custom agent dialog',
    'components/agents/CustomAcpAgentDialog.tsx',
    'Agents',
    'Add custom agent',
    // The dialog's title: the page's own "Add custom agent" button stays painted behind it.
    ['Add Custom ACP Agent']
  ),
  {
    id: 'settings.icon-picker',
    area: 'settings',
    title: 'Custom agent icon picker',
    source: { overlay: ['components/agents/IconPicker.tsx'] },
    steps: [
      DASHBOARD,
      PREFERENCES,
      step('c-page', [page('Agents')], see('Add custom agent')),
      step('d-dialog', [click(css('[role="dialog"] button:has-text("Add custom agent")'))]),
      step('e-picker', [click(css('button[title="Choose icon"]'))], see('Choose icon'))
    ]
  },
  {
    id: 'settings.remove-custom-agent',
    area: 'settings',
    title: 'Remove custom agent confirm',
    source: { overlay: ['components/settings/AcpAgentsSettings.tsx'] },
    blocked:
      'needs a custom agent added in settings; the scripted agent is registered per device and is not listed as removable',
    steps: []
  },
  prefDialog(
    'mcp-server',
    'Add MCP server dialog',
    'components/settings/McpServerDialog.tsx',
    'MCP servers',
    'Add server',
    ['Add MCP server']
  ),
  {
    id: 'settings.mcp-row-menu',
    area: 'settings',
    title: 'MCP server row menu',
    source: { overlay: ['components/settings/RowMenu.tsx'] },
    blocked: NO_MCP_SERVER,
    steps: []
  },
  {
    id: 'settings.mcp-catalog-install',
    area: 'settings',
    title: 'MCP catalog install dialog',
    source: { overlay: ['components/settings/McpCatalogInstallDialog.tsx'] },
    steps: [
      DASHBOARD,
      PREFERENCES,
      step(
        'c-page',
        [page('MCP servers')],
        [...see('From the catalog'), { text: 'Loading the catalog', gone: true, timeoutMs: 15_000 }]
      ),
      step(
        'd-dialog',
        [click(css('[role="dialog"] >> role=button[name="Install"s]'))],
        [
          ...see('Cancel'),
          { text: 'Loading what this server needs', gone: true, timeoutMs: 15_000 },
          { text: 'Checking…', gone: true, timeoutMs: 15_000 }
        ]
      )
    ]
  },
  {
    id: 'settings.mcp-consent',
    area: 'settings',
    title: 'MCP server consent dialog',
    source: { overlay: ['components/settings/McpConsentDialog.tsx'] },
    blocked:
      'opens when an agent or a link asks to add an MCP server; the scripted agent asks none',
    steps: []
  },
  {
    id: 'settings.mcp-oauth-paste',
    area: 'settings',
    title: 'MCP OAuth code paste dialog',
    source: { overlay: ['components/settings/McpOAuthPasteDialog.tsx'] },
    blocked: 'needs an MCP server that signs in with OAuth; the seeded world has none',
    steps: []
  },
  {
    id: 'settings.clear-browser-profile',
    area: 'settings',
    title: 'Clear agent browser profile confirm',
    source: { overlay: ['components/settings/BrowserPolicySettings.tsx'] },
    blocked: 'browser rules are not available on the seeded host (no agent browser)',
    steps: []
  },
  prefDialog(
    'add-account',
    'Add account flow',
    'components/settings/provider/AddAccountFlow.tsx',
    'Accounts',
    'Add account',
    ['Add']
  ),
  {
    id: 'settings.claude-account-menu',
    area: 'settings',
    title: 'Claude account actions menu',
    source: { overlay: ['components/settings/provider/ClaudeAccountActions.tsx'] },
    steps: [
      DASHBOARD,
      PREFERENCES,
      step('c-page', [page('Accounts')], see('Claude Code')),
      step('d-menu', [click(css('button[aria-label="Actions for Default"]'))], see('Rename'))
    ]
  },
  {
    id: 'settings.codex-account-menu',
    area: 'settings',
    title: 'Codex account actions menu',
    source: { overlay: ['components/settings/provider/CodexAccountActions.tsx'] },
    steps: [
      DASHBOARD,
      PREFERENCES,
      step('c-page', [page('Accounts')], see('Codex')),
      step(
        'd-menu',
        [click(css('button[aria-label="Actions for Default" i] >> nth=1'))],
        see('Rename')
      )
    ]
  },
  {
    id: 'settings.rename-account',
    area: 'settings',
    title: 'Rename account dialog',
    source: { overlay: ['components/settings/provider/AccountNameDialog.tsx'] },
    steps: [
      DASHBOARD,
      PREFERENCES,
      step('c-page', [page('Accounts')], see('Claude Code')),
      step('d-menu', [click(css('button[aria-label="Actions for Default"]'))], see('Rename')),
      step('e-dialog', [click(css('[role="menuitem"]:has-text("Rename")'))], see('Rename account'))
    ]
  },
  {
    id: 'settings.claude-remove-account',
    area: 'settings',
    title: 'Remove Claude account confirm',
    source: { overlay: ['components/settings/provider/ProviderSettings.tsx'] },
    prepare: seedAccounts,
    steps: [
      DASHBOARD,
      PREFERENCES,
      step('c-page', [page('Accounts')], see('Claude Code')),
      step(
        'd-menu',
        [click(css(`button[aria-label="Actions for ${CLAUDE_ACCOUNT}"]`))],
        see('Remove')
      ),
      step(
        'e-confirm',
        [click(css('[role="menuitem"]:has-text("Remove")'))],
        see(`Remove ${CLAUDE_ACCOUNT}?`)
      )
    ]
  },
  {
    id: 'settings.codex-remove-account',
    area: 'settings',
    title: 'Remove Codex account confirm',
    source: { overlay: ['components/settings/provider/CodexProviderSettings.tsx'] },
    prepare: seedAccounts,
    steps: [
      DASHBOARD,
      PREFERENCES,
      step('c-page', [page('Accounts')], see('Codex')),
      step(
        'd-menu',
        [click(css(`button[aria-label="Actions for ${CODEX_ACCOUNT}"]`))],
        see('Remove')
      ),
      step(
        'e-confirm',
        [click(css('[role="menuitem"]:has-text("Remove")'))],
        see(`Remove ${CODEX_ACCOUNT}?`)
      )
    ]
  },
  {
    id: 'settings.auto-switch-risk',
    area: 'settings',
    title: 'Automatic account switching risk confirm',
    source: { overlay: ['components/settings/provider/account-provider-terms.tsx'] },
    prepare: seedAccounts,
    steps: [
      DASHBOARD,
      PREFERENCES,
      step('c-page', [page('Accounts')], see('Switch accounts automatically')),
      step(
        'd-confirm',
        [click(label('Switch accounts automatically', 'switch'))],
        see('Switch Claude accounts automatically?', 'Turn on anyway')
      )
    ]
  },
  {
    id: 'settings.antigravity-account-menu',
    area: 'settings',
    title: 'Antigravity account actions menu',
    source: { overlay: ['components/settings/provider/AntigravityAccountActions.tsx'] },
    blocked: NO_ANTIGRAVITY,
    steps: []
  },
  {
    id: 'settings.antigravity-remove-account',
    area: 'settings',
    title: 'Remove Antigravity account confirm',
    source: { overlay: ['components/settings/provider/AntigravityProviderSettings.tsx'] },
    blocked: NO_ANTIGRAVITY,
    steps: []
  },
  {
    id: 'settings.antigravity-sign-in',
    area: 'settings',
    title: 'Antigravity sign-in dialog',
    source: { overlay: ['components/settings/provider/AntigravitySignInDialog.tsx'] },
    blocked: 'starts a real Antigravity sign-in, which needs the Antigravity CLI and the network',
    steps: []
  },
  {
    id: 'settings.claude-sign-in',
    area: 'settings',
    title: 'Claude sign-in link dialog',
    source: { overlay: ['components/settings/provider/LinkSignInDialog.tsx'] },
    blocked: 'starts a real Claude sign-in, which needs the claude CLI and the network',
    steps: []
  },
  {
    id: 'settings.codex-sign-in',
    area: 'settings',
    title: 'Codex sign-in dialog',
    source: { overlay: ['components/settings/provider/CodexSignInDialog.tsx'] },
    blocked: 'starts a real Codex sign-in, which needs the codex CLI and the network',
    steps: []
  },
  // Remote access (#2840): Add a device, and the two device confirms.
  {
    id: 'settings.remote-access-add-device',
    area: 'settings',
    title: 'Remote access: Add a device sheet',
    source: { overlay: ['components/settings/remote-access/AddDeviceSheet.tsx'] },
    blocked:
      'the hero offers Connect a device only while this computer is shared; the seeded host has no Troupe Connect link or web address, so it offers Set up; covered by RemoteAccessSettings.test.tsx and Rune settings_remote_access_tests.rs',
    steps: []
  },
  // Remote access: the guided flow in two steps, from the status card. Step 1 signs in with
  // this computer's name to edit; the seeded world has no Troupe Connect, so step 2 and a device
  // asking to join are covered by the unit tests of both clients.
  prefDialog(
    'remote-access-setup',
    'Remote access: Set up remote access (guided flow)',
    'components/settings/remote-access/SetupRemoteAccessDialog.tsx',
    'Remote access',
    'Set up',
    ['Step 1 of 2', "This computer's name", 'Sign in with GitHub', 'I run my own server']
  ),
  // Your computers → Add a computer: the shared steps in a dialog. The seeded host is signed out,
  // so under the three tabs It has a screen shows the signed-out line.
  prefDialog(
    'remote-access-add-computer',
    'Remote access: Add a computer dialog',
    'components/settings/remote-access/ComputersGroup.tsx',
    'Remote access',
    'Add a computer',
    ['It has a screen', "It's a server", 'I have a link']
  ),
  {
    id: 'settings.remote-access-device-confirms',
    area: 'settings',
    title:
      'Remote access: remove a device, remove them all, delete a removed one, and lower This device to View only',
    source: {
      overlay: [
        'components/settings/remote-access/DevicesGroup.tsx',
        'components/settings/remote-access/DevicesGroup.tsx',
        'components/settings/remote-access/DevicesGroup.tsx',
        'components/settings/remote-access/DevicesGroup.tsx'
      ]
    },
    blocked: 'needs an approved paired device and a removed one; the seeded host has none',
    steps: []
  },
  {
    id: 'settings.remote-access-device-access-menu',
    area: 'settings',
    title: "Remote access: a device's access menu (Full control or View only)",
    source: { overlay: ['components/settings/remote-access/DevicesGroup.tsx'] },
    blocked: 'needs an approved paired device; the seeded host has none',
    steps: []
  }
]
