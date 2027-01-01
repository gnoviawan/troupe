import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect, it } from 'vitest'

const HOST = 'src-tauri/src/'
const RUNE = 'apps/rune/crates/'
const REACT = 'src/renderer/'

/** The number that `const <name>` has in a Rust or TypeScript file; `at` picks one of a tuple. */
function limit(source: string): number {
  const [file, name, at] = source.split(' ')
  const text = readFileSync(resolve(process.cwd(), file), 'utf8')
  const value = new RegExp(`\\bconst ${name}\\b[^=\\n]*=\\s*([^;\\n]+)`).exec(text)?.[1]
  if (!value) throw new Error(`${file} has no const ${name}`)
  const plain = value.split('//')[0].replaceAll('_', '').replace(/[()]/g, '')
  const factors = plain.split(',')[Number(at ?? 0)].split('*').map(Number)
  return factors.reduce((product, factor) => product * factor, 1)
}

// Limits that the host and the clients each write down. If a client allows more than the host
// takes, it sends a name, icon or search that is refused; if it allows less, the user can't use
// what the host offers. A subagent's text and a changed-lines count would differ between a live
// chat and the same chat loaded again.
it.each([
  [
    'subagent lines in a chat',
    [
      `${HOST}acp/session_payload/subagent_messages.rs MAX_DURABLE_SUBAGENT_MESSAGES`,
      `${RUNE}model/src/acp/subagent.rs MAX_SUBAGENT_MESSAGES`,
      `${REACT}stores/acp-store/subagent-transcript.ts MAX_SUBAGENT_MESSAGES`
    ]
  ],
  [
    'characters of a subagent line',
    [
      `${HOST}acp/session_persistence/normalize.rs MAX_DURABLE_SUBAGENT_TEXT_CHARS`,
      `${RUNE}model/src/acp/subagent.rs MAX_SUBAGENT_TEXT_CHARS`,
      `${REACT}stores/acp-store/subagent-transcript.ts MAX_SUBAGENT_TEXT_CHARS`
    ]
  ],
  [
    'characters of a subagent line id',
    [
      `${HOST}acp/session_payload/subagent_messages.rs MAX_MESSAGE_ID_CHARS`,
      `${RUNE}model/src/acp/subagent.rs MAX_MESSAGE_ID_CHARS`,
      `${REACT}stores/acp-store/subagent-transcript.ts MAX_MESSAGE_ID_CHARS`
    ]
  ],
  [
    'characters of a subagent sender',
    [
      `${HOST}acp/session_payload/subagent_messages.rs MAX_SENDER_CHARS`,
      `${RUNE}model/src/acp/subagent.rs MAX_SENDER_CHARS`,
      `${REACT}stores/acp-store/subagent-transcript.ts MAX_SENDER_CHARS`
    ]
  ],
  [
    'characters of a parent tool id',
    [
      `${HOST}acp/client.rs MAX_PARENT_TOOL_CALL_ID_LEN`,
      `${HOST}acp/session_persistence/normalize.rs MAX_DURABLE_PARENT_TOOL_USE_ID_CHARS`,
      `${RUNE}model/src/acp/subagent.rs MAX_PARENT_ID_CHARS`,
      `${REACT}stores/acp-store/subagent-transcript.ts MAX_PARENT_ID_CHARS`
    ]
  ],
  [
    'size of a diff whose lines are counted',
    [
      `${HOST}acp/session_persistence/diff_stat.rs MAX_LCS_CELLS`,
      `${RUNE}model/src/acp/diff_stat.rs MAX_LCS_CELLS`,
      `${RUNE}ui/src/chat/diff.rs MAX_LCS_CELLS`,
      `${REACT}components/chat/tool-call-format.ts MAX_LCS_CELLS`
    ]
  ],
  [
    'depth of a counted diff',
    [
      `${HOST}acp/session_persistence/diff_stat.rs MAX_ANCHOR_DEPTH`,
      `${RUNE}model/src/acp/diff_stat.rs MAX_ANCHOR_DEPTH`,
      `${RUNE}ui/src/chat/diff.rs MAX_ANCHOR_DEPTH`,
      `${REACT}components/chat/tool-call-format.ts MAX_ANCHOR_DEPTH`
    ]
  ],
  [
    'characters of an MCP catalog search',
    [
      `${HOST}mcp_catalog/search.rs MAX_QUERY_CHARS`,
      `${RUNE}model/src/settings/mcp_catalog.rs MAX_QUERY_CHARS`,
      'src/shared/types/mcp-catalog.types.ts MCP_CATALOG_MAX_QUERY_CHARS'
    ]
  ],
  [
    'words of an MCP catalog search',
    [
      `${HOST}mcp_catalog/search.rs MAX_QUERY_TERMS`,
      `${RUNE}model/src/settings/mcp_catalog.rs MAX_QUERY_TERMS`,
      'src/shared/types/mcp-catalog.types.ts MCP_CATALOG_MAX_QUERY_TERMS'
    ]
  ],
  [
    'characters of a subagent profile description',
    [
      `${HOST}acp/orchestrator/settings.rs MAX_DESCRIPTION_CHARS`,
      `${RUNE}model/src/settings/subagents.rs MAX_DESCRIPTION_CHARS`,
      `${REACT}pages/app-preferences/subagent-profiles/profile-model.ts MAX_DESCRIPTION_CHARS`
    ]
  ],
  [
    'subagents at once',
    [
      `${HOST}acp/orchestrator/settings.rs MAX_RUNNING_BOUNDS 1`,
      `${RUNE}model/src/settings/subagents.rs RUNNING 1`,
      `${REACT}pages/app-preferences/subagent-settings-group.tsx MAX_RUNNING`
    ]
  ],
  [
    'subagents below each other',
    [
      `${HOST}acp/orchestrator/settings.rs MAX_DEPTH_BOUNDS 1`,
      `${RUNE}model/src/settings/subagents.rs DEPTH 1`,
      `${REACT}pages/app-preferences/subagent-settings-group.tsx MAX_DEPTH`
    ]
  ],
  [
    'bytes of a custom agent icon',
    [
      `${HOST}acp/troupe_overlay.rs MAX_ICON_BYTES`,
      `${RUNE}model/src/settings/custom_agents.rs MAX_ICON_BYTES`,
      `${REACT}components/agents/CustomAcpAgentDialog.tsx MAX_ICON_BYTES`,
      `${REACT}components/agents/IconPicker.tsx MAX_ICON_FILE_BYTES`
    ]
  ],
  [
    'characters of an account name',
    [
      `${HOST}acp/codex_accounts/mod.rs MAX_NAME_CHARS`,
      `${HOST}acp/claude_accounts/mod.rs MAX_NAME_CHARS`,
      `${HOST}acp/antigravity_accounts/mod.rs MAX_NAME_CHARS`,
      `${RUNE}app/src/settings_accounts_dialogs.rs MAX_NAME_CHARS`,
      `${REACT}components/settings/provider/AccountNameDialog.tsx MAX_NAME_CHARS`,
      `${REACT}components/settings/provider/account-dialog-parts.tsx MAX_NAME_CHARS`
    ]
  ],
  [
    'characters of a GitHub label',
    [
      `${HOST}github/edit.rs MAX_LABEL_NAME_CHARS`,
      `${REACT}components/github/GithubPicker.tsx LABEL_NAME_MAX`
    ]
  ],
  [
    'characters of a GitHub label description',
    [
      `${HOST}github/edit.rs MAX_LABEL_DESCRIPTION_CHARS`,
      `${REACT}components/github/GithubPicker.tsx LABEL_DESCRIPTION_MAX`
    ]
  ],
  [
    'characters of a branch name made from an issue',
    [
      `${HOST}acp/manager/worktree_branch.rs BRANCH_SLUG_MAX_LEN`,
      `${RUNE}model/src/github/handoff.rs BRANCH_SLUG_MAX`,
      `${REACT}lib/github-handoff/start.ts BRANCH_SLUG_MAX`
    ]
  ],
  [
    'files chosen in the browser pane',
    [
      `${HOST}web/ws/browser_pane_controls.rs MAX_CHOSEN_FILES`,
      `${RUNE}model/src/browser/mod.rs MAX_CHOSEN_FILES`
    ]
  ],
  [
    'zoom of the browser pane',
    [
      `${HOST}web/ws/browser_pane_controls.rs MAX_ZOOM`,
      `${HOST}browser_tab_manager.rs MAX_TAB_ZOOM`,
      `${RUNE}model/src/browser/session.rs MAX_BROWSER_ZOOM`,
      `${REACT}stores/browser-session-store.ts MAX_BROWSER_ZOOM`
    ]
  ],
  [
    'time of an automation agent step',
    [
      `${HOST}automation/model.rs AGENT_MAX_TIMEOUT_MS`,
      `${RUNE}app/src/automation_step_fields.rs AGENT_MAX_TIMEOUT_MS`
    ]
  ],
  [
    'tries of an automation agent step',
    [
      `${HOST}automation/model.rs AGENT_MAX_ATTEMPTS`,
      `${RUNE}app/src/automation_step_fields.rs AGENT_MAX_ATTEMPTS`
    ]
  ],
  [
    'time of an automation tool step',
    [
      `${HOST}automation/model.rs MCP_MAX_TIMEOUT_MS`,
      `${RUNE}app/src/automation_step_fields.rs MCP_MAX_TIMEOUT_MS`
    ]
  ]
])('the host and the clients have the same limit: %s', (_, sources) => {
  const limits = Object.fromEntries(sources.map((source) => [source, limit(source)]))
  const host = limit(sources[0])
  expect(host).toBeGreaterThan(0)
  expect(limits).toEqual(Object.fromEntries(sources.map((source) => [source, host])))
})
