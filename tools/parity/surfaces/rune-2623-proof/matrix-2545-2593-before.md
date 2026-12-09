# Parity matrix: rune-web against react (dist-web), desktop profile

Surfaces: 194 (ported 0, needs-review 6, partial 0, broken 1, blocked 77, unverified 110, pending-unit 0).
Zero difference on every step: exact 0 of 194, perceptual 0 of 194.

| Score | All surfaces | Measured surfaces only |
| --- | ---: | ---: |
| Unweighted | 0.0% | 0.0% |
| Usage-weighted | 0.0% | 0.0% |

## By area

| Area | Weight | Surfaces | Ported | Needs review | Partial | Broken | Not measured | Area score |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| chat | 17 | 32 | 0 | 1 | 0 | 0 | 31 | 0.0% |
| composer | 14 | 5 | 0 | 0 | 0 | 0 | 5 | 0.0% |
| terminal | 14 | 11 | 0 | 0 | 0 | 0 | 11 | 0.0% |
| rail | 9 | 22 | 0 | 1 | 0 | 0 | 21 | 0.0% |
| git | 9 | 16 | 0 | 2 | 0 | 1 | 13 | 0.0% |
| explorer | 7 | 5 | 0 | 0 | 0 | 0 | 5 | 0.0% |
| editor | 7 | 6 | 0 | 0 | 0 | 0 | 6 | 0.0% |
| settings | 4 | 45 | 0 | 2 | 0 | 0 | 43 | 0.0% |
| palette | 3 | 1 | 0 | 0 | 0 | 0 | 1 | 0.0% |
| theme | 2 | 1 | 0 | 0 | 0 | 0 | 1 | 0.0% |
| shortcuts | 1 | 1 | 0 | 0 | 0 | 0 | 1 | 0.0% |
| dialogs | 1 | 12 | 0 | 0 | 0 | 0 | 12 | 0.0% |
| automations | 1 | 10 | 0 | 0 | 0 | 0 | 10 | 0.0% |
| github | 1 | 8 | 0 | 0 | 0 | 0 | 8 | 0.0% |
| browser | 1 | 1 | 0 | 0 | 0 | 0 | 1 | 0.0% |
| remote | 0.5 | 1 | 0 | 0 | 0 | 0 | 1 | 0.0% |
| ssh | 0.5 | 11 | 0 | 0 | 0 | 0 | 11 | 0.0% |
| snapshots | 0.5 | 4 | 0 | 0 | 0 | 0 | 4 | 0.0% |
| canvas | 0.5 | 2 | 0 | 0 | 0 | 0 | 2 | 0.0% |

## Surfaces

Status is `ported` only when no step differs perceptually, or when a review in `tools/parity/reviews.ts` covers the difference (marked reviewed). Any other difference reads `needs-review`. Reference and candidate count passed actions plus checks over the total. Mismatch is exact / perceptual for the last step, over the full frame (1280x800 on desktop, 390x844 on the phone) and over the region the surface names. Text, icons and boxes are the perceptual mismatch within the pixels of each part, over the region when there is one. Max exact and max perceptual are the most mismatched pixels in the full frame of any step.

| Surface | Area | Status | Reference | Candidate | Full | Region | Text | Icons | Boxes | Max exact px | Max perceptual px |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `rail.project-list` Project list and switching | rail | needs-review | 9/9 | 9/9 | 2.9% / 0.54% | 5.7% / 0.43% | 6.66% | 6.03% | 0.00% | 30124 | 5586 |
| `rail.project-menu` Project context menu | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.archived-project-menu` Archived project context menu | rail | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `rail.project-colour` Project colour picker | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.project-settings` Project settings: General | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.delete-project` Delete project confirm | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.delete-group` Delete group confirm | rail | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `rail.group-menu` Group context menu | rail | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `rail.new-project` Add project menu and new project modal | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.new-project-modal` New project modal | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.directory-picker` Directory picker (web Browse) | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.new-group` New group modal | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.new-worktree` New worktree modal | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.project-busy` Project busy confirm | rail | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `rail.chat-menu` Chat row menu | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.collapse` Collapse the rail | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.project-card` Project card on hover (collapsed rail) | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.chat-peek` Collapsed-rail chat peek | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.quick-chats-peek` Quick chats peek | rail | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `rail.quick-chat-delete` Delete quick chat confirm | rail | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `rail.worktree-switcher` Worktree switcher popover | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.worktree-row-menu` Worktree row context menu | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.transcript` Open a chat: transcript, tool cards, result | chat | needs-review | 7/7 | 7/7 | 14.4% / 2.17% | 20.2% / 2.62% | 19.44% | 15.64% | 0.77% | 147354 | 22229 |
| `chat.agent-launcher` Agent and model menu | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.table-zoom` Markdown table full screen | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.table-download` Table download menu | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.delete-confirm` Delete chat confirm | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.import` Import chats dialog | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.reload-confirm` Reload chat confirm | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.image-lightbox` Chat image lightbox | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.image-gallery` Chat image gallery | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.attachment-viewer` Full-screen attachment image viewer | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.attachment-hover` Attachment hover card | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.context-usage` Context usage menu | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.status-chip` Status rail segment panel | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.subagent-stop` Stop sub-agent confirm | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.subagent-sheet` Sub-agent panel sheet | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.ask-user` Ask-user question card | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.elicitation` Elicitation prompt | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.mcp-install` MCP install approval card | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.header-model-menu` Chat header model menu | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.header-option-menu` Chat header config option menu | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.selector-option-rows` Model selector option sub-menu | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.selector-effort-rows` Model selector effort sub-menu | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.claude-account-choice` Claude account choice menu at the limit | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.claude-account-chip` Claude account chip menu | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.codex-account-chip` Codex account chip menu | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.codex-limit-notice` Codex limit notice menu | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.launcher-overlay` Agent launcher overlay | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.launcher-agent-picker` Launcher agent picker | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.launcher-model-picker` Launcher model picker | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.browser-auth` Agent browser sign-in dialog | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.sign-in-elicitation` Agent sign-in elicitation dialog | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `composer.mention` Mention menu (@) | composer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `composer.slash` Slash command menu (/) | composer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `composer.history` Prompt history | composer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `composer.add-menu` Add to chat menu | composer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `composer.connectors` Connectors menu | composer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `explorer.tree` File tree | explorer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `explorer.expand` Expand a folder | explorer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `explorer.context-menu` File context menu | explorer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `explorer.delete-confirm` Delete file confirm | explorer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `explorer.more-menu` Explorer more-actions menu | explorer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `editor.code` Code editor on a TypeScript file | editor | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `editor.markdown` Markdown editor | editor | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `editor.go-to-line` Go to line | editor | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `editor.outline-depth` Outline heading depth menu | editor | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `editor.unsaved-close` Unsaved changes on close | editor | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `editor.app-close` Unsaved changes on app close | editor | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `git.changes` Changes panel: staged, unstaged, untracked, history | git | needs-review | 10/10 | 10/10 | 49.9% / 1.57% |  | 10.79% | 12.19% | 0.54% | 510655 | 16067 |
| `git.diff` Diff view of an unstaged file | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.branch-menu` Branch menu | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.create-branch` Create branch dialog | git | needs-review | 9/9 | 9/9 | 91.4% / 0.46% |  | 3.20% | 0.56% | 0.09% | 936241 | 14995 |
| `git.switch-with-changes` Uncommitted changes on branch switch | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.amend-pushed` Amend a pushed commit confirm | git | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `git.discard-confirm` Discard changes confirm | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.stash-menu` Stash menu | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.stash-dialog` Stash changes dialog | git | broken | 9/9 | 8/9 | 90.2% / 0.55% |  | 3.13% | 1.64% | 0.20% | 923374 | 13839 |
| `git.history` Git history in the main panel | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.history-filter` History filter matches a ref name | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.history-empty` Empty history copy | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.history-scope` History scope menu | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.history-author` History author menu | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.commit-diff` Commit diff from history | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.pane` Git tab in a pane | git | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.new-tab-menu` New tab menu | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.open` Open a terminal from the tool strip | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.context-menu` Terminal context menu | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.strip-shells` Tool strip shell menu | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.close-confirm` Close terminal confirm | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.tab-menu` Tab context menu | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.close-tabs` Close tabs confirm | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.command-history` Command history | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.command-history-clear` Clear command history confirm | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.session-interrupted` Session Interrupted overlay after the shell exits | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.command-separators` Lines between commands in the scrollback | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `theme.picker` Colour theme picker | theme | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `shortcuts.menu` Keyboard shortcuts menu | shortcuts | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `palette.open` Command palette from Search | palette | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `dialogs.report-bug` Report a bug dialog | dialogs | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `dialogs.text-context-menu` Text field context menu | dialogs | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `dialogs.external-link` Open external link confirm | dialogs | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `dialogs.whats-new` What's new after an update | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `remote.access` Remote agent access popover | remote | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app` App preferences: Preferences | settings | needs-review | 14/14 | 14/14 | 31.4% / 3.04% |  | 11.26% | 4.01% | 1.75% | 321710 | 31174 |
| `settings.app-preferences` App preferences: Preferences | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-terminal` App preferences: Terminal | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-terminal-profiles` App preferences: Profiles | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-ai-agents` App preferences: Agents | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-subagents` App preferences: Sub-agents | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-skills` App preferences: Skills | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-provider` App preferences: Accounts | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-mcp-servers` App preferences: MCP servers | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-browser` App preferences: Browser | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-troupe-mcp` App preferences: Troupe MCP | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-shortcuts` App preferences: Keyboard shortcuts | settings | needs-review | 18/18 | 18/18 | 8.6% / 1.41% |  | 6.05% | 1.24% | 0.69% | 174503 | 27828 |
| `settings.app-about` App preferences: About | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-updates` App preferences: About, Updates | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.project-shell` Project settings: Shell | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.project-env-vars` Project settings: Environment variables | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.project-symlinks` Project settings: Worktree symlinks | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.project-provider` Project settings: Accounts | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.project-browser` Project settings: Browser | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.project-unsaved` Project settings unsaved changes confirm | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.reset-all` Reset all settings confirm | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.reset-shortcuts` Reset all shortcuts confirm | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.terminal-profile` New terminal profile dialog | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.custom-agent` Add custom agent dialog | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.icon-picker` Custom agent icon picker | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.remove-custom-agent` Remove custom agent confirm | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.mcp-server` Add MCP server dialog | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.mcp-row-menu` MCP server row menu | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.mcp-catalog-install` MCP catalog install dialog | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.mcp-consent` MCP server consent dialog | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.mcp-oauth-paste` MCP OAuth code paste dialog | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.clear-browser-profile` Clear agent browser profile confirm | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.add-account` Add account flow | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.claude-account-menu` Claude account actions menu | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.codex-account-menu` Codex account actions menu | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.rename-account` Rename account dialog | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.claude-remove-account` Remove Claude account confirm | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.codex-remove-account` Remove Codex account confirm | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.auto-switch-risk` Automatic account switching risk confirm | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.claude-sign-in` Claude sign-in link dialog | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.codex-sign-in` Codex sign-in dialog | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `device-trust.paired-devices` Paired devices list in Settings → About | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `device-trust.pairing-qr` Device pairing QR and access choice | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `device-trust.revoke-confirm` Revoke paired device confirm dialog | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `device-trust.pending-approval` Waiting for approval full-screen gate | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `device-trust.rejected` This device was not approved full-screen gate | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `ssh.panel-menu` SSH section menu | ssh | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `ssh.panel-context-menu` SSH section context menu | ssh | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `ssh.host-editor` SSH host editor | ssh | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `ssh.host-menu` SSH host row menu | ssh | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `ssh.host-context-menu` SSH host row context menu | ssh | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `ssh.delete-host` Delete SSH host confirm | ssh | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `ssh.close-session` Close SSH session confirm | ssh | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `ssh.file-editor` Remote file editor | ssh | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `ssh.new-entry` Remote file explorer new file dialog | ssh | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `ssh.delete-entry` Remote file explorer delete confirm | ssh | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `ssh.replace-files` Remote file explorer replace files confirm | ssh | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `snapshots.page` Workspace snapshots page | snapshots | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `snapshots.create` Create snapshot dialog | snapshots | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `snapshots.delete` Delete snapshot confirm | snapshots | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `snapshots.restore` Restore snapshot confirm | snapshots | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `automations.list` Automations list | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `automations.detail` Automation detail | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `automations.delete` Delete automation confirm | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `automations.secrets` Automation secrets dialog | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `automations.editor` Automation canvas editor with the inspector | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `automations.inspector-fields` Trigger Once, next runs, agent limits and MCP arguments | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `automations.discard` Discard unsaved automation changes confirm | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `automations.template-suggestions` Template field suggestions | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `automations.picker` Inspector picker field | automations | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `automations.add-node` Add a step menu | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `github.panel` GitHub side panel on a project without a GitHub remote | github | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `github.item` GitHub issue or pull request tab | github | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `github.choice-menu` GitHub choice menu | github | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `github.handoff` GitHub hand-off dialog | github | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `github.item-menu` GitHub item actions menu | github | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `github.item-state-menu` GitHub item state menu | github | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `github.merge-confirm` Merge pull request confirm | github | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `github.picker` GitHub picker popover | github | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.dashboard` Workspace dashboard | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `shell.chat-route` Chat route opened from its rail row | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `shell.not-found` Page not found | dialogs | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `shell.canvas` Design canvas tab | canvas | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `shell.canvas-unsaved` Canvas not saved on close | canvas | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.browser` Browser tab | browser | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.gate-web-token-gate-screen` Web access token gate | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.gate-server-setup-wizard` Server setup wizard | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.gate-restarting-screen` Restarting screen | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.gate-error-fallback` Crash screen | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.gate-onboarding` First-run onboarding | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |

## Differences

- `rail.project-list` `a-dashboard`: 5586 px in the 1250x783 region at 22,17 (text 6.90%, icons 6.38%, boxes 0.15%)
- `rail.project-list` `b-switch-beta`: 5529 px in the 1243x788 region at 22,12 (text 6.51%, icons 6.11%, boxes 0.18%)
- `chat.transcript` `a-dashboard`: 5586 px in the 1250x783 region at 22,17 (text 6.90%, icons 6.38%, boxes 0.15%)
- `chat.transcript` `b-open`: 22229 px in the 1263x792 region at 9,8 (text 16.19%, icons 11.79%, boxes 0.64%)
- `git.changes` `a-dashboard`: 5586 px in the 1250x783 region at 22,17 (text 6.90%, icons 6.38%, boxes 0.15%)
- `git.changes` `b-changes`: 13839 px in the 1250x784 region at 22,16 (text 9.30%, icons 9.62%, boxes 0.32%)
- `git.changes` `c-select`: 16067 px in the 1250x792 region at 22,8 (text 10.79%, icons 12.19%, boxes 0.54%)
- `git.create-branch` `a-dashboard`: 5586 px in the 1250x783 region at 22,17 (text 6.90%, icons 6.38%, boxes 0.15%)
- `git.create-branch` `b-changes`: 13839 px in the 1250x784 region at 22,16 (text 9.30%, icons 9.62%, boxes 0.32%)
- `git.create-branch` `c-menu`: 14995 px in the 1255x784 region at 22,16 (text 9.79%, icons 9.50%, boxes 0.38%)
- `git.create-branch` `d-dialog`: 4672 px in the 424x198 region at 428,301 (text 3.20%, icons 0.56%, boxes 0.09%)
- `git.stash-dialog` `a-dashboard`: 5586 px in the 1250x783 region at 22,17 (text 6.90%, icons 6.38%, boxes 0.15%)
- `git.stash-dialog` `b-changes`: 13839 px in the 1250x784 region at 22,16 (text 9.30%, icons 9.62%, boxes 0.32%)
- `git.stash-dialog` `c-menu`: 13557 px in the 1250x784 region at 22,16 (text 9.02%, icons 9.50%, boxes 0.32%)
- `git.stash-dialog` `d-dialog`: 5669 px in the 424x230 region at 428,285 (text 3.13%, icons 1.64%, boxes 0.20%)
- `settings.app` `a-dashboard`: 5586 px in the 1250x783 region at 22,17 (text 6.90%, icons 6.38%, boxes 0.15%)
- `settings.app` `b-preferences`: 27828 px in the 1219x688 region at 21,27 (text 8.23%, icons 5.24%, boxes 1.75%)
- `settings.app` `c-search`: 28299 px in the 1230x688 region at 10,27 (text 8.61%, icons 5.77%, boxes 1.82%)
- `settings.app` `d-search-open`: 29481 px in the 1218x680 region at 22,27 (text 10.75%, icons 3.81%, boxes 1.65%)
- `settings.app` `e-search-empty`: 31174 px in the 1230x680 region at 10,27 (text 11.26%, icons 4.01%, boxes 1.75%)
- `settings.app-shortcuts` `a-dashboard`: 5586 px in the 1250x783 region at 22,17 (text 6.90%, icons 6.38%, boxes 0.15%)
- `settings.app-shortcuts` `b-preferences`: 27828 px in the 1219x688 region at 21,27 (text 8.23%, icons 5.24%, boxes 1.75%)
- `settings.app-shortcuts` `c-page`: 14061 px in the 1219x772 region at 21,27 (text 5.96%, icons 1.09%, boxes 0.67%)
- `settings.app-shortcuts` `d-filter-empty`: 5753 px in the 1205x591 region at 21,27 (text 1.95%, icons 1.07%, boxes 0.38%)
- `settings.app-shortcuts` `e-filter-cleared`: 14061 px in the 1219x772 region at 21,27 (text 5.96%, icons 1.09%, boxes 0.67%)
- `settings.app-shortcuts` `f-conflict`: 17565 px in the 1219x773 region at 21,27 (text 6.98%, icons 1.32%, boxes 0.87%)
- `settings.app-shortcuts` `g-use-anyway`: 14431 px in the 1219x772 region at 21,27 (text 6.05%, icons 1.24%, boxes 0.69%)

## Flakes

| Surface | Attempt | Cause | Final status |
| --- | ---: | --- | --- |
| `git.stash-dialog` | 0 | candidate: present "WIP on current branch..." failed after 15012 ms | broken |
| `git.stash-dialog` | 1 | candidate: present "WIP on current branch..." failed after 15049 ms | broken |

## Driven interactions and literal results

- `rail.project-list`:
  - `a-dashboard`: present "alpha": reference pass 29 ms, candidate pass 26 ms; present "beta": reference pass 22 ms, candidate pass 53 ms; present "gamma": reference pass 14 ms, candidate pass 15 ms; present "delta": reference pass 3 ms, candidate pass 17 ms; present "What should we do in alpha?": reference pass 1 ms, candidate pass 4 ms; present "Chat Scenario Agent": reference pass 2 ms, candidate pass 19 ms
  - `b-switch-beta`: click #project-item-matrix-beta (reference ok; candidate ok via recorded-point); present "What should we do in beta?": reference pass 2 ms, candidate pass 2 ms; present "Chat Scenario Agent": reference pass 1 ms, candidate pass 1 ms
- `rail.project-menu`: not run
- `rail.archived-project-menu`: needs an archived project, which the seeded world does not hold
- `rail.project-colour`: not run
- `rail.project-settings`: not run
- `rail.delete-project`: not run
- `rail.delete-group`: needs a project group, which the seeded world does not hold (seeding groups is a follow-up)
- `rail.group-menu`: needs a project group, which the seeded world does not hold (seeding groups is a follow-up)
- `rail.new-project`: not run
- `rail.new-project-modal`: not run
- `rail.directory-picker`: not run
- `rail.new-group`: not run
- `rail.new-worktree`: not run
- `rail.project-busy`: opens only when the host refuses a delete or archive because a process is running
- `rail.chat-menu`: not run
- `rail.collapse`: not run
- `rail.project-card`: not run
- `rail.chat-peek`: not run
- `rail.quick-chats-peek`: needs a quick chat (a chat with no project), which the seeded world does not hold
- `rail.quick-chat-delete`: needs a quick chat (a chat with no project), which the seeded world does not hold
- `rail.worktree-switcher`: not run
- `rail.worktree-row-menu`: not run
- `chat.transcript`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 9 ms, candidate pass 12 ms; present "Chat Scenario Agent": reference pass 156 ms, candidate pass 6 ms
  - `b-open`: click "How does the web client decide which routes rend" (reference ok; candidate ok via text); wait 1500 ms (reference ok; candidate ok via none); present "Where else is the chat route parsed?": reference pass 2 ms, candidate pass 3 ms; present "One more place parses it": reference pass 1 ms, candidate pass 1 ms; gone "Scroll to latest": reference pass 1 ms, candidate pass 7 ms
- `chat.agent-launcher`: not run
- `chat.table-zoom`: not run
- `chat.table-download`: not run
- `chat.delete-confirm`: not run
- `chat.import`: not run
- `chat.reload-confirm`: opens only when the host asks to reload a chat that has unsent work
- `chat.image-lightbox`: needs an image in the chat, and the scripted agent sends none
- `chat.image-gallery`: needs an image in the chat, and the scripted agent sends none
- `chat.attachment-viewer`: needs an image attached in the composer; the seeded world has no image file
- `chat.attachment-hover`: needs an image attached in the composer; the seeded world has no image file
- `chat.context-usage`: needs an agent that reports context usage; the scripted agent reports none
- `chat.status-chip`: needs sub-agents, background work or changed files in the chat
- `chat.subagent-stop`: needs a running sub-agent, which the scripted agent never starts
- `chat.subagent-sheet`: needs a running sub-agent, which the scripted agent never starts
- `chat.ask-user`: needs an agent question; the scripted agent asks none
- `chat.elicitation`: needs an MCP elicitation; the scripted agent sends none
- `chat.mcp-install`: needs an agent mcp_install request; the scripted agent sends none
- `chat.header-model-menu`: needs an agent that offers models and config options; the scripted agent offers none
- `chat.header-option-menu`: needs an agent that offers models and config options; the scripted agent offers none
- `chat.selector-option-rows`: needs an agent that offers models and config options; the scripted agent offers none
- `chat.selector-effort-rows`: needs an agent that offers models and config options; the scripted agent offers none
- `chat.claude-account-choice`: needs a Claude agent signed in with accounts, which the seeded world does not hold
- `chat.claude-account-chip`: needs a Claude agent signed in with accounts, which the seeded world does not hold
- `chat.codex-account-chip`: needs a Codex agent signed in with accounts, which the seeded world does not hold
- `chat.codex-limit-notice`: needs a Codex agent signed in with accounts, which the seeded world does not hold
- `chat.launcher-overlay`: the launcher overlay opens only as a fallback (no agent set up, or a sign-in); New chat opens an empty chat
- `chat.launcher-agent-picker`: the launcher overlay opens only as a fallback (no agent set up, or a sign-in); New chat opens an empty chat
- `chat.launcher-model-picker`: the launcher overlay opens only as a fallback (no agent set up, or a sign-in); New chat opens an empty chat
- `chat.browser-auth`: needs an agent that asks for a browser sign-in
- `chat.sign-in-elicitation`: needs an agent that asks for a sign-in
- `composer.mention`: not run
- `composer.slash`: not run
- `composer.history`: not run
- `composer.add-menu`: not run
- `composer.connectors`: not run
- `explorer.tree`: not run
- `explorer.expand`: not run
- `explorer.context-menu`: not run
- `explorer.delete-confirm`: not run
- `explorer.more-menu`: not run
- `editor.code`: not run
- `editor.markdown`: not run
- `editor.go-to-line`: not run
- `editor.outline-depth`: not run
- `editor.unsaved-close`: not run
- `editor.app-close`: opens only when the desktop window is closed with unsaved files; the web client has no window to close
- `git.changes`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 66 ms, candidate pass 7 ms; present "Chat Scenario Agent": reference pass 7 ms, candidate pass 8 ms
  - `b-changes`: click [Changes] (reference ok; candidate ok via text); present "app.ts": reference pass 2 ms, candidate pass 5 ms; present "README.md": reference pass 1 ms, candidate pass 1 ms; present "notes.txt": reference pass 1 ms, candidate pass 1 ms; present "link the guide": reference pass 1 ms, candidate pass 1 ms
  - `c-select`: click "README.md" (reference ok; candidate ok via text); ctrl-click "notes.txt" (reference ok; candidate ok via text); present "2 selected": reference pass 3 ms, candidate pass 1 ms
- `git.diff`: not run
- `git.branch-menu`: not run
- `git.create-branch`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 39 ms, candidate pass 14 ms; present "Chat Scenario Agent": reference pass 21 ms, candidate pass 28 ms
  - `b-changes`: click [Changes] (reference ok; candidate ok via text); present "README.md": reference pass 2 ms, candidate pass 1 ms; present "notes.txt": reference pass 1 ms, candidate pass 1 ms
  - `c-menu`: click [data-testid="side-panel-header"] button:has-text("main") (reference ok; candidate ok via recorded-point); present "Create new branch...": reference pass 2 ms, candidate pass 6 ms
  - `d-dialog`: click "Create new branch..." (reference ok; candidate ok via text); present "Create New Branch": reference pass 2 ms, candidate pass 3 ms
- `git.switch-with-changes`: not run
- `git.amend-pushed`: needs a pushed last commit; the seeded repo has no remote
- `git.discard-confirm`: not run
- `git.stash-menu`: not run
- `git.stash-dialog`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 133 ms, candidate pass 5 ms; present "Chat Scenario Agent": reference pass 162 ms, candidate pass 1 ms
  - `b-changes`: click [Changes] (reference ok; candidate ok via text); present "README.md": reference pass 2 ms, candidate pass 4 ms; present "notes.txt": reference pass 1 ms, candidate pass 6 ms
  - `c-menu`: click [Stash changes] (reference ok; candidate ok via text)
  - `d-dialog`: click [Stash changes] (reference ok; candidate ok via text); present "Stash Changes": reference pass 2 ms, candidate pass 1 ms; present "WIP on current branch...": reference pass 1 ms, candidate FAIL 15050 ms
- `git.history`: not run
- `git.history-filter`: not run
- `git.history-empty`: not run
- `git.history-scope`: not run
- `git.history-author`: not run
- `git.commit-diff`: not run
- `git.pane`: opens only from the changed-files panel of a chat status chip, and the scripted agent changes no files
- `terminal.new-tab-menu`: not run
- `terminal.open`: not run
- `terminal.context-menu`: not run
- `terminal.strip-shells`: not run
- `terminal.close-confirm`: not run
- `terminal.tab-menu`: not run
- `terminal.close-tabs`: not run
- `terminal.command-history`: not run
- `terminal.command-history-clear`: not run
- `terminal.session-interrupted`: not run
- `terminal.command-separators`: not run
- `theme.picker`: not run
- `shortcuts.menu`: not run
- `palette.open`: not run
- `dialogs.report-bug`: not run
- `dialogs.text-context-menu`: not run
- `dialogs.external-link`: not run
- `dialogs.whats-new`: opens once after the app updates to a newer version; the seeded world never updates
- `remote.access`: the shared-live host is desktop only; the web client shows its connection status in that slot
- `settings.app`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 21 ms, candidate pass 7 ms; present "Chat Scenario Agent": reference pass 13 ms, candidate pass 23 ms
  - `b-preferences`: click [Settings] (reference ok; candidate ok via text); present "Preferences": reference pass 2 ms, candidate pass 10 ms; present "Interface zoom": reference pass 2 ms, candidate pass 12 ms
  - `c-search`: click input[aria-label="Search settings"] (reference ok; candidate ok via recorded-point); type "scrollback" (reference ok; candidate ok via key); present "1 result": reference pass 2 ms, candidate pass 1 ms; present "Scrollback": reference pass 1 ms, candidate pass 1 ms
  - `d-search-open`: click nav button:has-text("Scrollback") (reference ok; candidate ok via recorded-point); present "Lines kept in terminal history. More lines use more memory. Applies to new terminals.": reference pass 2 ms, candidate pass 6 ms
  - `e-search-empty`: click input[aria-label="Search settings"] (reference ok; candidate ok via recorded-point); type "zzqx" (reference ok; candidate ok via key); present "No settings match "scrollbackzzqx".": reference pass 1 ms, candidate pass 1 ms
- `settings.app-preferences`: not run
- `settings.app-terminal`: not run
- `settings.app-terminal-profiles`: not run
- `settings.app-ai-agents`: not run
- `settings.app-subagents`: not run
- `settings.app-skills`: not run
- `settings.app-provider`: not run
- `settings.app-mcp-servers`: not run
- `settings.app-browser`: not run
- `settings.app-troupe-mcp`: not run
- `settings.app-shortcuts`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 65 ms, candidate pass 10 ms; present "Chat Scenario Agent": reference pass 155 ms, candidate pass 25 ms
  - `b-preferences`: click [Settings] (reference ok; candidate ok via text); present "Preferences": reference pass 2 ms, candidate pass 13 ms; present "Interface zoom": reference pass 1 ms, candidate pass 3 ms
  - `c-page`: click [Keyboard shortcuts] (reference ok; candidate ok via text); present "Reset all": reference pass 2 ms, candidate pass 1 ms
  - `d-filter-empty`: click input[aria-label="Filter shortcuts"] (reference ok; candidate ok via recorded-point); type "zzqx" (reference ok; candidate ok via key); present "No shortcuts match "zzqx".": reference pass 2 ms, candidate pass 1 ms
  - `e-filter-cleared`: click button:has-text("Clear filter") (reference ok; candidate ok via recorded-point); present "Show or hide projects": reference pass 2 ms, candidate pass 1 ms
  - `f-conflict`: click [aria-label="Record Show or hide projects shortcut"] (reference ok; candidate ok via recorded-point); press F2 (reference ok; candidate ok via key); present "Conflicts with "Rename file". Both commands keep these keys if you use it anyway.": reference pass 2 ms, candidate pass 4 ms; present "Use anyway": reference pass 1 ms, candidate pass 1 ms
  - `g-use-anyway`: click button:has-text("Use anyway") (reference ok; candidate ok via recorded-point); present "Default": reference pass 2 ms, candidate pass 1 ms
- `settings.app-about`: not run
- `settings.app-updates`: the version card and Updates are desktop-only (the web client updates with its server)
- `settings.project-shell`: not run
- `settings.project-env-vars`: not run
- `settings.project-symlinks`: not run
- `settings.project-provider`: not run
- `settings.project-browser`: not run
- `settings.project-unsaved`: not run
- `settings.reset-all`: not run
- `settings.reset-shortcuts`: not run
- `settings.terminal-profile`: not run
- `settings.custom-agent`: not run
- `settings.icon-picker`: not run
- `settings.remove-custom-agent`: needs a custom agent added in settings; the scripted agent is registered per device and is not listed as removable
- `settings.mcp-server`: not run
- `settings.mcp-row-menu`: needs a configured MCP server, which the seeded world does not hold
- `settings.mcp-catalog-install`: not run
- `settings.mcp-consent`: opens when an agent or a link asks to add an MCP server; the scripted agent asks none
- `settings.mcp-oauth-paste`: needs an MCP server that signs in with OAuth; the seeded world has none
- `settings.clear-browser-profile`: browser rules are not available on the seeded host (no agent browser)
- `settings.add-account`: not run
- `settings.claude-account-menu`: not run
- `settings.codex-account-menu`: not run
- `settings.rename-account`: not run
- `settings.claude-remove-account`: needs a signed-in Claude or Codex account; the seeded host has only signed-out default rows
- `settings.codex-remove-account`: needs a signed-in Claude or Codex account; the seeded host has only signed-out default rows
- `settings.auto-switch-risk`: needs two accounts of one provider; the seeded host has only the default row
- `settings.claude-sign-in`: starts a real Claude sign-in, which needs the claude CLI and the network
- `settings.codex-sign-in`: starts a real Codex sign-in, which needs the codex CLI and the network
- `device-trust.paired-devices`: not run
- `device-trust.pairing-qr`: seeded parity world runs a loopback-only server without a LAN listener or tunnel route (pairing.create returns PAIRING_UNAVAILABLE) and uses a 6-hour-ahead frozen clock; covered by Rune device_trust_tests.rs and React DeviceTrust.test.tsx
- `device-trust.revoke-confirm`: requires an approved paired device row in the seeded host; covered by Rune device_trust_tests.rs and React DeviceTrust.test.tsx
- `device-trust.pending-approval`: the seeded matrix client signs in as an already-authorized device; covered by Rune device_trust_tests.rs and React DeviceTrust.test.tsx
- `device-trust.rejected`: requires an operator to reject a pending pairing request; covered by Rune device_trust_tests.rs and React DeviceTrust.test.tsx
- `ssh.panel-menu`: React draws the SSH section only in the Tauri desktop app. The seeded world has the profile matrix-bastion. Rune web draws the section only when the page carries hostLocalToken for that desktop server.
- `ssh.panel-context-menu`: React draws the SSH section only in the Tauri desktop app. The seeded world has the profile matrix-bastion. Rune web draws the section only when the page carries hostLocalToken for that desktop server.
- `ssh.host-editor`: React draws the SSH section only in the Tauri desktop app. The seeded world has the profile matrix-bastion. Rune web draws the section only when the page carries hostLocalToken for that desktop server.
- `ssh.host-menu`: React draws the SSH section only in the Tauri desktop app. The seeded world has the profile matrix-bastion. Rune web draws the section only when the page carries hostLocalToken for that desktop server.
- `ssh.host-context-menu`: React draws the SSH section only in the Tauri desktop app. The seeded world has the profile matrix-bastion. Rune web draws the section only when the page carries hostLocalToken for that desktop server.
- `ssh.delete-host`: React draws the SSH section only in the Tauri desktop app. The seeded world has the profile matrix-bastion. Rune web draws the section only when the page carries hostLocalToken for that desktop server.
- `ssh.close-session`: needs a connected SSH session in the desktop app; the seeded world has no SSH host
- `ssh.file-editor`: needs a connected SSH session in the desktop app; the seeded world has no SSH host
- `ssh.new-entry`: needs a connected SSH session in the desktop app; the seeded world has no SSH host
- `ssh.delete-entry`: needs a connected SSH session in the desktop app; the seeded world has no SSH host
- `ssh.replace-files`: needs a connected SSH session in the desktop app; the seeded world has no SSH host
- `snapshots.page`: not run
- `snapshots.create`: not run
- `snapshots.delete`: not run
- `snapshots.restore`: not run
- `automations.list`: not run
- `automations.detail`: not run
- `automations.delete`: not run
- `automations.secrets`: not run
- `automations.editor`: not run
- `automations.inspector-fields`: not run
- `automations.discard`: not run
- `automations.template-suggestions`: not run
- `automations.picker`: the picker is the tool field of an MCP tool step, enabled only when its MCP server lists tools; the seeded world has no MCP server
- `automations.add-node`: not run
- `github.panel`: not run
- `github.item`: needs a project with a GitHub remote and a signed-in gh; the seeded repo has no remote and the host has no gh sign-in
- `github.choice-menu`: needs a project with a GitHub remote and a signed-in gh; the seeded repo has no remote and the host has no gh sign-in
- `github.handoff`: needs a project with a GitHub remote and a signed-in gh; the seeded repo has no remote and the host has no gh sign-in
- `github.item-menu`: needs a project with a GitHub remote and a signed-in gh; the seeded repo has no remote and the host has no gh sign-in
- `github.item-state-menu`: needs a project with a GitHub remote and a signed-in gh; the seeded repo has no remote and the host has no gh sign-in
- `github.merge-confirm`: needs a project with a GitHub remote and a signed-in gh; the seeded repo has no remote and the host has no gh sign-in
- `github.picker`: needs a project with a GitHub remote and a signed-in gh; the seeded repo has no remote and the host has no gh sign-in
- `shell.dashboard`: not run
- `shell.chat-route`: not run
- `shell.not-found`: not run
- `shell.canvas`: not run
- `shell.canvas-unsaved`: opens only when a canvas fails to save as its project closes; the seeded host saves it
- `shell.browser`: browser tabs are native webviews in the desktop app; the web client cannot open one
- `shell.gate-web-token-gate-screen`: the matrix signs every client in with the seeded token, so the token gate never shows
- `shell.gate-server-setup-wizard`: shows only in the desktop app before a server is configured
- `shell.gate-restarting-screen`: shows only while the desktop app restarts its server
- `shell.gate-error-fallback`: shows only after the renderer throws, which no seeded step causes
- `shell.gate-onboarding`: shows only on a first run with no projects; the seeded world has four
