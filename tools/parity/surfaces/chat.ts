import {
  DETAIL_SUBAGENTS,
  FORM_MESSAGE,
  HOLD_REPLY,
  MATRIX_PROMPTS,
  QUESTION,
  RETRY_LINE,
  STEER_REPLY
} from '../agent/matrix-agent'
import type { Action, Surface } from '../types'
import { ATTACH_IMAGE, useOptionsAgent, useSteeringAgent } from '../world'
import {
  CHAT_SETTLED,
  choose,
  click,
  css,
  DASHBOARD,
  hover,
  id,
  label,
  openChat,
  press,
  see,
  step,
  txt,
  type,
  wait,
  wheel
} from './dsl'

const LAUNCHER_FALLBACK =
  'the launcher overlay opens only as a fallback (no agent set up, or a sign-in); New chat opens an empty chat'
const NO_CLAUDE =
  'the chip shows only in a chat on the Claude agent signed in through the claude CLI (the host probes it with `claude auth status`); the scripted agent is not Claude and the matrix host has no claude CLI'
const NO_CODEX =
  'the chip shows only in a chat on the Codex agent signed in through the codex CLI; the scripted agent is not Codex and the matrix host has no codex CLI'
const NO_ANTIGRAVITY =
  'needs an Antigravity agent signed in with accounts, which the seeded world does not hold'
/** The dashboard on the options agent: its launcher pill reads the model, not the agent. */
const OPTIONS_DASHBOARD = step(
  'a-dashboard',
  [],
  see('What should we do in alpha?', 'Matrix Large')
)
const MODEL_PANEL = step(
  'b-panel',
  [click(id('agent-model-selector-trigger'))],
  see('Matrix Large', 'Matrix Fast', 'Medium')
)
/** The image in the composer, from the add menu's file chooser. */
const ATTACHED = step(
  'b-attach',
  [click(label('Add to chat')), choose(txt('Add files or photos'), ATTACH_IMAGE)],
  see('matrix.png')
)
const composerField = click(css('[contenteditable="true"], textarea'))
/** Send `prompt` from the launcher composer: the scripted agent's reply takes `settleMs` to land. */
const ask = (prompt: string, settleMs = 4000): Action[] => [
  composerField,
  type(prompt),
  press('Enter'),
  wait(settleMs)
]
const chatMenu = click(css('button[aria-label^="More actions for How does"]'))

/**
 * Open `title`'s detail from the agents tray, after `matrix subagent-detail` announced one
 * running, one done and one failed subagent (the tray's rows: "1 working · 1 done · 1 failed").
 */
const OPEN_DETAIL = (title: string) => [
  step('b-collapsed', ask(MATRIX_PROMPTS.subagentDetail, 5000), see('1 working')),
  step('c-detail', [click(txt('1 working')), wait(600), click(txt(title)), wait(900)], see(title))
]

const THREAD_WINDOW = {
  id: 'chat.thread-window',
  area: 'chat',
  title: 'A missing chat in its own window',
  source: { journey: 'thread-window' },
  start: { hash: '#/popout/c/missing-chat', ready: 'This chat no longer exists.' },
  steps: [
    step(
      'a-missing',
      [],
      see(
        'This chat no longer exists.',
        'It was deleted, or the link is out of date.',
        'Close window'
      )
    )
  ]
} satisfies Surface

export const CHAT: Surface[] = [
  THREAD_WINDOW,
  {
    id: 'chat.transcript',
    area: 'chat',
    title: 'Open a chat: transcript, tool cards, result',
    source: { screen: 'pane', name: 'agent-chat' },
    roi: '[data-slot="message-scroller-viewport"]',
    steps: [
      DASHBOARD,
      step(
        'b-open',
        [openChat, wait(1500)],
        [
          ...see('Where else is the chat route parsed?', 'One more place parses it'),
          // The scroller's button text: gone once the transcript rests at its end.
          { text: 'Scroll to latest', gone: true, timeoutMs: 15_000 }
        ]
      )
    ]
  },
  {
    id: 'chat.agent-launcher',
    area: 'chat',
    title: 'Agent and model menu',
    source: {
      overlay: [
        'components/chat/agent-model-selector/AgentModelSelector.tsx',
        'components/chat/agent-model-selector/mobile/MobileModelSheet.tsx'
      ]
    },
    steps: [
      DASHBOARD,
      step(
        'b-menu',
        [click(id('agent-model-selector-trigger'))],
        see('This agent gives no model choice.')
      )
    ]
  },
  {
    id: 'chat.table-zoom',
    area: 'chat',
    title: 'Markdown table full screen',
    source: { overlay: ['components/chat/chat-markdown-table.tsx'] },
    steps: [
      DASHBOARD,
      step('b-open', [openChat, wait(1500)], CHAT_SETTLED),
      step(
        'c-zoom',
        [click(css('[data-streamdown="table-toolbar"] button[aria-label="View fullscreen"]'))],
        see('Table')
      )
    ]
  },
  {
    id: 'chat.table-download',
    area: 'chat',
    title: 'Table download menu',
    source: { journey: 'starter' },
    steps: [
      DASHBOARD,
      step('b-open', [openChat, wait(1500)], CHAT_SETTLED),
      step(
        'c-scroll',
        [wheel(txt('Where else is the chat route parsed?', false), -2800), wait(500)],
        see('WorkspaceDashboard')
      ),
      step('d-menu', [click(label('Download table'))], see('CSV', 'Markdown'))
    ]
  },
  {
    id: 'chat.delete-confirm',
    area: 'chat',
    title: 'Delete chat confirm',
    source: { overlay: ['components/chat/ChatHistoryTab.tsx'] },
    steps: [
      DASHBOARD,
      step('b-menu', [chatMenu], see('Delete chat')),
      step('c-confirm', [click(txt('Delete chat'))], see('Cancel'))
    ]
  },
  {
    id: 'chat.import',
    area: 'chat',
    title: 'Import chats dialog',
    source: { overlay: ['components/chat/ImportChatsDialog.tsx'] },
    steps: [
      DASHBOARD,
      step(
        'b-dialog',
        [click(label('Add project or folder group')), click(txt('Import chats', false))],
        see('Import chats')
      )
    ]
  },
  {
    id: 'chat.reload-confirm',
    area: 'chat',
    title: 'Reload chat confirm',
    source: { overlay: ['components/chat/ReloadChatConfirmDialog.tsx'] },
    blocked: 'opens only when the host asks to reload a chat that has unsent work',
    steps: []
  },
  {
    id: 'chat.image-lightbox',
    area: 'chat',
    title: 'Chat image lightbox',
    source: { overlay: ['components/chat/ChatMedia.tsx'] },
    steps: [
      DASHBOARD,
      step('b-media', ask(MATRIX_PROMPTS.media, 12000), see('Media samples')),
      step('c-open', [click(css('img[alt="red"]'))], see('1 of 2'))
    ]
  },
  {
    id: 'chat.image-gallery',
    area: 'chat',
    title: 'Chat image gallery',
    source: { overlay: ['components/chat/ChatMedia.tsx'] },
    steps: [
      DASHBOARD,
      step(
        'b-ask',
        [
          click(css('[contenteditable="true"], textarea')),
          type('matrix media'),
          press('Enter'),
          wait(12000)
        ],
        see('Media samples', 'demo.mp4')
      )
    ]
  },
  {
    // #2951: OpenCode's retry line with the provider's error, in place of "Working…".
    id: 'chat.opencode-retry',
    area: 'chat',
    title: 'Running turn waiting on an OpenCode retry',
    source: { journey: 'starter' },
    steps: [DASHBOARD, step('b-retrying', ask(MATRIX_PROMPTS.retry, 5000), see(RETRY_LINE))]
  },
  {
    // #2541: a running turn with two sub-agents, captured twice mid-run. The second frame is
    // taken while both still run, so a canvas that stops painting mid-turn shows the first
    // frame's elapsed times against the reference's later ones.
    id: 'chat.subagents-running',
    area: 'chat',
    title: 'Running turn with two sub-agents',
    source: { journey: 'starter' },
    steps: [
      DASHBOARD,
      step('b-running', ask(MATRIX_PROMPTS.subagent, 5000), see('2 working')),
      // The agents tray is collapsed until opened: open it to read the rows.
      step(
        'c-expanded',
        [click(txt('2 working')), wait(600)],
        see('Explore the router', 'Write the router tests')
      ),
      step('d-still-running', [wait(15000)], see('Explore the router', 'Write the router tests'))
    ]
  },
  {
    id: 'chat.attachment-viewer',
    area: 'chat',
    title: 'Full-screen attachment image viewer',
    source: { overlay: ['components/chat/AttachmentImageViewer.tsx'] },
    // A tap on the chip opens the viewer; a mouse keeps the hover card (chat.attachment-hover).
    profile: 'phone',
    blocked:
      'opens only on a tap, so it is a phone surface, and the phone composer\'s add sheet has no "Add files or photos" row to choose a file from (the 15 s wait for it timed out in the React phone run); the fixture image is ready (`ATTACH_IMAGE`), the phone steps are not written',
    steps: []
  },
  {
    id: 'chat.attachment-hover',
    area: 'chat',
    title: 'Attachment hover card',
    source: { overlay: ['components/ai-elements/attachments.tsx'] },
    // The card holds the image alone, so its frame is the check.
    steps: [DASHBOARD, ATTACHED, step('c-hover', [hover(label('matrix.png')), wait(800)])]
  },
  {
    id: 'chat.context-usage',
    area: 'chat',
    title: 'Context usage menu',
    source: {
      overlay: [
        'components/chat/ContextUsageIndicator.tsx',
        'components/chat/ContextUsageIndicator.tsx'
      ]
    },
    prepare: useOptionsAgent,
    steps: [
      OPTIONS_DASHBOARD,
      // The ring shows from the second report: the first is the agent's bootstrap.
      step('b-first', ask(MATRIX_PROMPTS.plan), see('Here is the plan for the router work.')),
      step('c-second', ask(MATRIX_PROMPTS.plan, 3000)),
      step('d-menu', [click(css('button[aria-label^="Context "]'))], see('Context window'))
    ]
  },
  {
    // The agents tray above the composer (#2975), driven by the scripted agent's two running
    // sub-agents (`matrix subagent`): the 32px strip collapsed, its rows expanded (Stop only on
    // the one the agent can stop), then settled once that Stop ends both (dimmed avatars, no
    // spinner). The "Subagents + Background" frame needs a background command, which the
    // scripted agent never leaves running; `use-agents-tray.test.tsx` and the Rune tray tests
    // cover it until the agent can.
    id: 'chat.agents-tray',
    area: 'chat',
    title: 'Agents tray: collapsed, expanded, settled',
    source: { overlay: ['components/chat/AgentsTray.tsx'] },
    roi: '[data-agents-tray]',
    steps: [
      DASHBOARD,
      step('b-collapsed', ask(MATRIX_PROMPTS.subagent, 5000), see('2 working')),
      step(
        'c-expanded',
        [click(txt('2 working')), wait(600)],
        see('Explore the router', 'Write the router tests', 'Click a row to open it')
      ),
      step(
        'd-settled',
        [click(label('Stop Explore the router', 'button')), wait(2500)],
        see('1 done · 1 stopped')
      )
    ]
  },
  {
    id: 'chat.subagent-stop',
    area: 'chat',
    title: 'Stop sub-agent confirm',
    source: { overlay: ['components/chat/SubagentRowStop.tsx'] },
    // The stop control beside a sub-agent row is the phone list's.
    profile: 'phone',
    blocked:
      '`matrix subagent` runs two sub-agents on the phone, but the rows of the running turn carry no "Stop Explore the router" button in the React phone run (15 s wait timed out); the phone list that mounts SubagentRowStop is not located yet',
    steps: []
  },
  {
    id: 'chat.subagent-sheet',
    area: 'chat',
    title: 'Sub-agent panel sheet',
    source: { overlay: ['components/chat/SubagentSurface.tsx'] },
    steps: [
      DASHBOARD,
      step(
        'b-running',
        ask(MATRIX_PROMPTS.subagent, 5000),
        see('Explore the router', 'Write the router tests')
      ),
      step('c-panel', [click(txt('Explore the router'))], see("You can't message it."))
    ]
  },
  {
    id: 'chat.subagent-detail-running',
    area: 'chat',
    title: 'Subagent detail: running',
    source: { journey: 'subagent-detail' },
    roi: '[data-subagent-detail]',
    steps: [
      DASHBOARD,
      ...OPEN_DETAIL(DETAIL_SUBAGENTS.running.title),
      step('d-footer', [], see('It reports back to this chat when it finishes.', 'Stop', 'Working'))
    ]
  },
  {
    id: 'chat.subagent-detail-done',
    area: 'chat',
    title: 'Subagent detail: done',
    source: { journey: 'subagent-detail' },
    roi: '[data-subagent-detail]',
    steps: [
      DASHBOARD,
      ...OPEN_DETAIL(DETAIL_SUBAGENTS.done.title),
      step('d-done', [], see('Done', "You can't message it."))
    ]
  },
  {
    id: 'chat.subagent-detail-result-only',
    area: 'chat',
    title: 'Subagent detail: result only',
    source: { journey: 'subagent-detail' },
    blocked:
      'the result-only state needs a subagent whose agent reports the final result but no steps (`caps.transcript` final, an orchestrated run); the scripted agent speaks the RFD `subagent_update` form, which is a live transcript, so it cannot produce S13 yet. The Rune and React unit tests cover it (`subagent_detail_tests.rs`, `SubagentDetail.test.tsx`)',
    steps: []
  },
  {
    id: 'chat.subagent-detail-failed',
    area: 'chat',
    title: 'Subagent detail: failed',
    source: { journey: 'subagent-detail' },
    roi: '[data-subagent-detail]',
    steps: [
      DASHBOARD,
      ...OPEN_DETAIL(DETAIL_SUBAGENTS.failed.title),
      step('d-failed', [], see('Failed', DETAIL_SUBAGENTS.failed.error))
    ]
  },
  {
    id: 'chat.steer',
    area: 'chat',
    title: 'Steer a queued prompt into the running turn',
    source: { journey: 'steer' },
    prepare: useSteeringAgent,
    steps: [
      DASHBOARD,
      step('b-hold', ask(MATRIX_PROMPTS.hold, 3000), see(HOLD_REPLY)),
      // A second send while the turn runs lands in the queue.
      step(
        'c-queued',
        [composerField, type('use staging'), press('Enter'), wait(1500)],
        see('1 queued')
      ),
      step(
        'd-steered',
        [click(label('Steer')), wait(3000)],
        see('Steered', 'use staging', `${STEER_REPLY} use staging`)
      )
    ]
  },
  {
    id: 'chat.ask-user',
    area: 'chat',
    title: 'Ask-user question card',
    source: { overlay: ['components/chat/AskUserQuestion.tsx'] },
    steps: [
      DASHBOARD,
      step('b-question', ask(MATRIX_PROMPTS.question), see(QUESTION, 'feature/router')),
      step('c-picked', [click(txt('feature/router', false))], see('Submit'))
    ]
  },
  {
    id: 'chat.elicitation',
    area: 'chat',
    title: 'Elicitation prompt',
    source: { overlay: ['components/chat/ElicitationPrompt.tsx'] },
    steps: [
      DASHBOARD,
      step('b-form', ask(MATRIX_PROMPTS.form), see(FORM_MESSAGE, 'Runs')),
      // The required whole number is empty, so Submit stops at the field.
      step('c-required', [click(txt('Submit'))], see('Runs'))
    ]
  },
  {
    id: 'chat.mcp-install',
    area: 'chat',
    title: 'MCP install approval card',
    source: { overlay: ['components/chat/McpInstallCard.tsx'] },
    blocked: 'needs an agent mcp_install request; the scripted agent sends none',
    steps: []
  },
  {
    id: 'chat.header-selector-modal',
    area: 'chat',
    title: 'Chat header selector (phone modal)',
    source: { overlay: ['components/chat/AgentHeader.tsx'] },
    profile: 'phone',
    blocked:
      'the options agent gives the phone launcher a model pill ("Matrix Large Medium") and no mode chip, so the SelectorModal that holds a mode or config option list never opens (the "Ask first" wait timed out in the React phone run)',
    steps: []
  },
  {
    id: 'chat.header-model-menu',
    area: 'chat',
    title: 'Chat header model menu',
    source: { overlay: ['components/chat/AgentHeader.tsx'] },
    blocked:
      'AgentHeader.ConfigChip has no caller outside its tests: the model and Thinking options open in the agent-model-selector panel (chat.selector-*), so this menu never opens in the app',
    steps: []
  },
  {
    id: 'chat.header-option-menu',
    area: 'chat',
    title: 'Chat header config option menu',
    source: { overlay: ['components/chat/AgentHeader.tsx'] },
    prepare: useOptionsAgent,
    steps: [
      OPTIONS_DASHBOARD,
      step('b-mode', [click(txt('Ask first'))], see('Accept edits', 'Plan'))
    ]
  },
  {
    id: 'chat.selector-option-rows',
    area: 'chat',
    title: 'Model selector option sub-menu',
    source: {
      overlay: [
        'components/chat/agent-model-selector/SelectorOptionRows.tsx',
        'components/chat/agent-model-selector/SelectorOptionRows.tsx'
      ]
    },
    prepare: useOptionsAgent,
    steps: [
      OPTIONS_DASHBOARD,
      MODEL_PANEL,
      step('c-flyout', [click(txt('Style', false))], see('Terse', 'Detailed'))
    ]
  },
  {
    id: 'chat.selector-effort-rows',
    area: 'chat',
    title: 'Model selector effort sub-menu',
    source: {
      overlay: [
        'components/chat/agent-model-selector/SelectorOptionRows.tsx',
        'components/chat/agent-model-selector/SelectorOptionRows.tsx'
      ]
    },
    prepare: useOptionsAgent,
    steps: [
      OPTIONS_DASHBOARD,
      MODEL_PANEL,
      step(
        'c-flyout',
        [click(label('Edit Matrix Large, thinking Medium'))],
        see('Low', 'Medium', 'High')
      )
    ]
  },
  {
    id: 'chat.claude-account-choice',
    area: 'chat',
    title: 'Claude account choice menu at the limit',
    source: { overlay: ['components/chat/claude-account/AccountChoiceMenu.tsx'] },
    blocked: NO_CLAUDE,
    steps: []
  },
  {
    id: 'chat.claude-account-chip',
    area: 'chat',
    title: 'Claude account chip menu',
    source: { overlay: ['components/chat/claude-account/ClaudeAccountChip.tsx'] },
    blocked: NO_CLAUDE,
    steps: []
  },
  {
    id: 'chat.codex-account-chip',
    area: 'chat',
    title: 'Codex account chip menu',
    source: { overlay: ['components/chat/codex-account/CodexAccountChip.tsx'] },
    blocked: NO_CODEX,
    steps: []
  },
  {
    id: 'chat.codex-limit-notice',
    area: 'chat',
    title: 'Codex limit notice menu',
    source: { overlay: ['components/chat/codex-account/CodexLimitNotice.tsx'] },
    blocked: NO_CODEX,
    steps: []
  },
  {
    id: 'chat.antigravity-account-chip',
    area: 'chat',
    title: 'Antigravity account chip menu',
    source: { overlay: ['components/chat/antigravity-account/AntigravityAccountChip.tsx'] },
    blocked: NO_ANTIGRAVITY,
    steps: []
  },
  {
    id: 'chat.antigravity-limit-notice',
    area: 'chat',
    title: 'Antigravity limit notice menu',
    source: { overlay: ['components/chat/antigravity-account/AntigravityLimitNotice.tsx'] },
    blocked: NO_ANTIGRAVITY,
    steps: []
  },
  {
    id: 'chat.launcher-overlay',
    area: 'chat',
    title: 'Agent launcher overlay',
    source: { overlay: ['components/workspace/PaneContent.tsx'] },
    blocked: LAUNCHER_FALLBACK,
    steps: []
  },
  {
    id: 'chat.launcher-agent-picker',
    area: 'chat',
    title: 'Launcher agent picker',
    source: { overlay: ['components/agents/launcher/pickers.tsx'] },
    blocked: LAUNCHER_FALLBACK,
    steps: []
  },
  {
    id: 'chat.launcher-model-picker',
    area: 'chat',
    title: 'Launcher model picker',
    source: { overlay: ['components/agents/launcher/pickers.tsx'] },
    blocked: LAUNCHER_FALLBACK,
    steps: []
  },
  {
    id: 'chat.browser-auth',
    area: 'chat',
    title: 'Agent browser sign-in dialog',
    source: { overlay: ['components/agents/BrowserAuthDialog.tsx'] },
    blocked: 'needs an agent that asks for a browser sign-in',
    steps: []
  },
  {
    id: 'chat.sign-in-elicitation',
    area: 'chat',
    title: 'Agent sign-in elicitation dialog',
    source: { overlay: ['components/agents/SignInElicitationDialog.tsx'] },
    blocked: 'needs an agent that asks for a sign-in',
    steps: []
  }
]
