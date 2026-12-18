# Parity matrix: rune-web against react (E:\tmp\ra-a\dist-web), desktop profile

Surfaces: 232 (ported 0, needs-review 1, partial 0, broken 0, blocked 77, unverified 154, pending-unit 0).
Zero difference on every step: exact 0 of 232, perceptual 0 of 232.

| Score | All surfaces | Measured surfaces only |
| --- | ---: | ---: |
| Unweighted | 0.0% | 0.0% |
| Usage-weighted | 0.0% | 0.0% |

## By area

| Area | Weight | Surfaces | Ported | Needs review | Partial | Broken | Not measured | Area score |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| chat | 17 | 34 | 0 | 0 | 0 | 0 | 34 | 0.0% |
| composer | 14 | 5 | 0 | 0 | 0 | 0 | 5 | 0.0% |
| terminal | 14 | 11 | 0 | 0 | 0 | 0 | 11 | 0.0% |
| rail | 9 | 26 | 0 | 0 | 0 | 0 | 26 | 0.0% |
| git | 9 | 16 | 0 | 0 | 0 | 0 | 16 | 0.0% |
| explorer | 7 | 7 | 0 | 0 | 0 | 0 | 7 | 0.0% |
| editor | 7 | 9 | 0 | 0 | 0 | 0 | 9 | 0.0% |
| side-panel | 5 | 1 | 0 | 0 | 0 | 0 | 1 | 0.0% |
| settings | 4 | 57 | 0 | 0 | 0 | 0 | 57 | 0.0% |
| palette | 3 | 1 | 0 | 0 | 0 | 0 | 1 | 0.0% |
| theme | 2 | 1 | 0 | 0 | 0 | 0 | 1 | 0.0% |
| shortcuts | 1 | 1 | 0 | 0 | 0 | 0 | 1 | 0.0% |
| dialogs | 1 | 13 | 0 | 0 | 0 | 0 | 13 | 0.0% |
| browser | 1 | 7 | 0 | 0 | 0 | 0 | 7 | 0.0% |
| notifications | 1 | 4 | 0 | 0 | 0 | 0 | 4 | 0.0% |
| automations | 1 | 10 | 0 | 0 | 0 | 0 | 10 | 0.0% |
| github | 1 | 8 | 0 | 0 | 0 | 0 | 8 | 0.0% |
| remote | 0.5 | 4 | 0 | 1 | 0 | 0 | 3 | 0.0% |
| ssh | 0.5 | 11 | 0 | 0 | 0 | 0 | 11 | 0.0% |
| snapshots | 0.5 | 4 | 0 | 0 | 0 | 0 | 4 | 0.0% |
| canvas | 0.5 | 2 | 0 | 0 | 0 | 0 | 2 | 0.0% |

## Surfaces

Status is `ported` only when no step differs perceptually, or when a review in `tools/parity/reviews.ts` covers the difference (marked reviewed). Any other difference reads `needs-review`. Reference and candidate count passed actions plus checks over the total. Mismatch is exact / perceptual for the last step, over the full frame (1280x800 on desktop, 390x844 on the phone) and over the region the surface names. Text, icons and boxes are the perceptual mismatch within the pixels of each part, over the region when there is one. Max exact and max perceptual are the most mismatched pixels in the full frame of any step.

| Surface | Area | Status | Reference | Candidate | Full | Region | Text | Icons | Boxes | Max exact px | Max perceptual px |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `rail.pop-out` Open a chat in its own window | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.project-list` Project list and switching | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.project-menu` Project context menu | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.archived-project-menu` Archived project context menu | rail | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `rail.project-colour` Project colour picker | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.project-settings` Project settings: General | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.delete-project` Delete project confirm | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.delete-group` Delete group confirm | rail | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `rail.group-menu` Group context menu | rail | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `rail.fold-menu` Fold project chats menu (Collapse all, Expand all, Focus mode) | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.new-project` Add project menu and new project modal | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.new-project-modal` New project modal | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.directory-picker` Directory picker (web Browse) | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.new-group` New group modal | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.new-worktree` New worktree modal | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.project-busy` Project busy confirm | rail | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `rail.chat-menu` Chat row menu | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.chat-folder-menu` Chat folder row and its menu | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.keyboard` Rail row keys: Up and Down between rows, P pins, E archives | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.collapse` Collapse the rail | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.project-card` Project card on hover (collapsed rail) | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.chat-peek` Collapsed-rail chat peek | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.quick-chats-peek` Quick chats peek | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.quick-chat-delete` Delete quick chat confirm | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.worktree-switcher` Worktree switcher popover | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.worktree-row-menu` Worktree row context menu | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.thread-window` A missing chat in its own window | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.transcript` Open a chat: transcript, tool cards, result | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.agent-launcher` Agent and model menu | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.table-zoom` Markdown table full screen | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.table-download` Table download menu | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.delete-confirm` Delete chat confirm | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.import` Import chats dialog | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.reload-confirm` Reload chat confirm | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.image-lightbox` Chat image lightbox | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.image-gallery` Chat image gallery | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.subagents-running` Running turn with two sub-agents | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.attachment-hover` Attachment hover card | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.context-usage` Context usage menu | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.status-chip` Status rail segment panel | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.subagent-sheet` Sub-agent panel sheet | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.ask-user` Ask-user question card | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.elicitation` Elicitation prompt | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.mcp-install` MCP install approval card | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.header-model-menu` Chat header model menu | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.header-option-menu` Chat header config option menu | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.selector-option-rows` Model selector option sub-menu | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.selector-effort-rows` Model selector effort sub-menu | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.claude-account-choice` Claude account choice menu at the limit | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.claude-account-chip` Claude account chip menu | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.codex-account-chip` Codex account chip menu | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.codex-limit-notice` Codex limit notice menu | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.antigravity-account-chip` Antigravity account chip menu | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `chat.antigravity-limit-notice` Antigravity limit notice menu | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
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
| `explorer.inline-name` Inline new file cancels when focus leaves | explorer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `explorer.create-during-search` New file stays visible while search hides the tree | explorer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `editor.code` Code editor on a TypeScript file | editor | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `editor.fold` Code folding | editor | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `editor.svg` SVG preview | editor | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `editor.markdown` Markdown editor | editor | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `editor.frontmatter` Markdown front matter properties | editor | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `editor.go-to-line` Go to line | editor | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `editor.outline-depth` Outline heading depth menu | editor | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `editor.unsaved-close` Unsaved changes on close | editor | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `editor.app-close` Unsaved changes on app close | editor | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `git.changes` Changes panel: staged, unstaged, untracked, history | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.diff` Diff view of an unstaged file | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.branch-menu` Branch menu | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.create-branch` Create branch dialog | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.switch-with-changes` Uncommitted changes on branch switch | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.amend-pushed` Amend a pushed commit confirm | git | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `git.discard-confirm` Discard changes confirm | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.stash-menu` Stash menu | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `git.stash-dialog` Stash changes dialog | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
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
| `remote.access` Remote button and popover (share this computer, open another computer) | remote | needs-review | 9/9 | 9/9 | 10.0% / 1.38% |  | 12.78% | 6.14% | 0.43% | 174361 | 14170 |
| `remote.add-computer` Add a computer sheet from the Remote popover | remote | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `remote.host-switcher` Saved host switcher popover | remote | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `remote.host-remove` Remove saved host confirmation | remote | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `browser.screenshot-menu` Browser screenshot menu | browser | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `browser.more-menu` Browser more menu | browser | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `browser.zoom` Browser page zoom popover | browser | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `browser.annotation-menus` Annotation ruler orientation menu and annotation list | browser | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `browser.tab-badge` Browser tab Agent and Annotating badge with its Stop | browser | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app` App preferences: Preferences | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-preferences` App preferences: Preferences | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-terminal` App preferences: Terminal | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-terminal-profiles` App preferences: Profiles | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-ai-agents` App preferences: Agents | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-subagents` App preferences: Sub-agents | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-skills` App preferences: Skills | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-provider` App preferences: Accounts | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-mcp-servers` App preferences: MCP servers | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-browser` App preferences: Browser | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-comu` App preferences: Computer Use | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-troupe-mcp` App preferences: Troupe MCP | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-experimental` App preferences: Experimental | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-shortcuts` App preferences: Keyboard shortcuts | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-about` App preferences: About | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.about-export-log` About: Export log menu | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-updates` App preferences: About, Updates | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.project-shell` Project settings: Shell | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.project-env-vars` Project settings: Environment variables | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.project-symlinks` Project settings: Worktree symlinks | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.project-provider` Project settings: Accounts | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.project-browser` Project settings: Browser | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.project-comu` Project settings: Computer Use | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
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
| `settings.claude-remove-account` Remove Claude account confirm | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.codex-remove-account` Remove Codex account confirm | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.auto-switch-risk` Automatic account switching risk confirm | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.antigravity-account-menu` Antigravity account actions menu | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.antigravity-remove-account` Remove Antigravity account confirm | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.antigravity-sign-in` Antigravity sign-in dialog | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.claude-sign-in` Claude sign-in link dialog | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.codex-sign-in` Codex sign-in dialog | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.remote-access-add-device` Remote access: Add a device sheet | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.remote-access-setup` Remote access: Set up remote access (guided flow) | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.remote-access-device-confirms` Remote access: remove a device, and lower This device to View only | settings | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `device-trust.paired-devices` Paired devices list in Settings → Remote access → Devices | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `device-trust.device-approval` Require approval for new devices switch in Settings → Remote access → Devices | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `device-trust.device-approval-on` Require approval for new devices, turned on from the host | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `device-trust.new-device-notice` New device signed in toast with Revoke and Dismiss | notifications | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `device-trust.view-only-banner` View only for now banner with the approve --code line | notifications | blocked | n/a | n/a |  |  |  |  |  |  |  |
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
| `automations.picker` Inspector picker field | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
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
| `notes.panel` Notes side panel | side-panel | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `shell.not-found` Page not found | dialogs | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `shell.canvas` Design canvas tab | canvas | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `shell.canvas-unsaved` Canvas not saved on close | canvas | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.browser` Browser tab | browser | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `browser.offline` Dev server cannot connect | browser | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.gate-web-token-gate-screen` Web access token gate | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.gate-server-setup-wizard` Server setup wizard | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.gate-restarting-screen` Restarting screen | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.gate-remote-policy-off-screen` Remote access turned off by the administrator | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.gate-error-fallback` Crash screen | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.gate-onboarding` First-run onboarding | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `notifications.push-move-confirm` Move push notifications here confirm | notifications | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `notifications.push` App preferences: Notifications & Web Push | notifications | unverified | n/a | n/a |  |  |  |  |  |  |  |

## Differences

- `remote.access` `a-dashboard`: 4375 px in the 1258x765 region at 22,17 (text 5.41%, icons 7.69%, boxes 0.08%)
- `remote.access` `b-popover`: 14170 px in the 1258x768 region at 22,17 (text 12.78%, icons 6.14%, boxes 0.43%)

## Flakes

No surface needed a rerun.

## Driven interactions and literal results

- `rail.pop-out`: not run
- `rail.project-list`: not run
- `rail.project-menu`: not run
- `rail.archived-project-menu`: needs an archived project, which the seeded world does not hold
- `rail.project-colour`: not run
- `rail.project-settings`: not run
- `rail.delete-project`: not run
- `rail.delete-group`: needs a project group, which the seeded world does not hold (seeding groups is a follow-up)
- `rail.group-menu`: needs a project group, which the seeded world does not hold (seeding groups is a follow-up)
- `rail.fold-menu`: not run
- `rail.new-project`: not run
- `rail.new-project-modal`: not run
- `rail.directory-picker`: not run
- `rail.new-group`: not run
- `rail.new-worktree`: not run
- `rail.project-busy`: opens only when the host refuses a delete or archive because a process is running
- `rail.chat-menu`: not run
- `rail.chat-folder-menu`: not run
- `rail.keyboard`: not run
- `rail.collapse`: not run
- `rail.project-card`: not run
- `rail.chat-peek`: not run
- `rail.quick-chats-peek`: not run
- `rail.quick-chat-delete`: not run
- `rail.worktree-switcher`: not run
- `rail.worktree-row-menu`: not run
- `chat.thread-window`: not run
- `chat.transcript`: not run
- `chat.agent-launcher`: not run
- `chat.table-zoom`: not run
- `chat.table-download`: not run
- `chat.delete-confirm`: not run
- `chat.import`: not run
- `chat.reload-confirm`: opens only when the host asks to reload a chat that has unsent work
- `chat.image-lightbox`: not run
- `chat.image-gallery`: not run
- `chat.subagents-running`: not run
- `chat.attachment-hover`: not run
- `chat.context-usage`: not run
- `chat.status-chip`: not run
- `chat.subagent-sheet`: not run
- `chat.ask-user`: not run
- `chat.elicitation`: not run
- `chat.mcp-install`: needs an agent mcp_install request; the scripted agent sends none
- `chat.header-model-menu`: AgentHeader.ConfigChip has no caller outside its tests: the model and Thinking options open in the agent-model-selector panel (chat.selector-*), so this menu never opens in the app
- `chat.header-option-menu`: not run
- `chat.selector-option-rows`: not run
- `chat.selector-effort-rows`: not run
- `chat.claude-account-choice`: the chip shows only in a chat on the Claude agent signed in through the claude CLI (the host probes it with `claude auth status`); the scripted agent is not Claude and the matrix host has no claude CLI
- `chat.claude-account-chip`: the chip shows only in a chat on the Claude agent signed in through the claude CLI (the host probes it with `claude auth status`); the scripted agent is not Claude and the matrix host has no claude CLI
- `chat.codex-account-chip`: the chip shows only in a chat on the Codex agent signed in through the codex CLI; the scripted agent is not Codex and the matrix host has no codex CLI
- `chat.codex-limit-notice`: the chip shows only in a chat on the Codex agent signed in through the codex CLI; the scripted agent is not Codex and the matrix host has no codex CLI
- `chat.antigravity-account-chip`: needs an Antigravity agent signed in with accounts, which the seeded world does not hold
- `chat.antigravity-limit-notice`: needs an Antigravity agent signed in with accounts, which the seeded world does not hold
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
- `explorer.inline-name`: not run
- `explorer.create-during-search`: not run
- `editor.code`: not run
- `editor.fold`: not run
- `editor.svg`: not run
- `editor.markdown`: not run
- `editor.frontmatter`: not run
- `editor.go-to-line`: not run
- `editor.outline-depth`: not run
- `editor.unsaved-close`: not run
- `editor.app-close`: opens only when the desktop window is closed with unsaved files; the web client has no window to close
- `git.changes`: not run
- `git.diff`: not run
- `git.branch-menu`: not run
- `git.create-branch`: not run
- `git.switch-with-changes`: not run
- `git.amend-pushed`: needs a pushed last commit; the seeded repo has no remote
- `git.discard-confirm`: not run
- `git.stash-menu`: not run
- `git.stash-dialog`: not run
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
- `remote.access`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 17 ms, candidate pass 3 ms; present "Chat Scenario Agent": reference pass 544 ms, candidate pass 2 ms
  - `b-popover`: click [Remote] (reference ok; candidate ok via text); present "Share this computer": reference pass 1 ms, candidate pass 1 ms; present "Remote access is off": reference pass 1 ms, candidate pass 1 ms; present "Set up": reference pass 1 ms, candidate pass 1 ms; present "Open another computer": reference pass 1 ms, candidate pass 1 ms; present "Sign in during setup and your other computers appear here.": reference pass 1 ms, candidate pass 1 ms; present "Remote access settings": reference pass 1 ms, candidate pass 1 ms
- `remote.add-computer`: Add a computer shows once this device is signed in to a Troupe account or has another computer saved; the seeded world has neither
- `remote.host-switcher`: opens from the phone drawer and the offline screen only; at desktop width the Remote popover lists the computers (remote.access)
- `remote.host-remove`: opens from the host picker, which the phone drawer and the offline screen show; the desktop strip has none
- `browser.screenshot-menu`: browser tabs are native webviews in the desktop app; the React web client cannot open one, so there is no web frame to compare
- `browser.more-menu`: browser tabs are native webviews in the desktop app; the React web client cannot open one, so there is no web frame to compare
- `browser.zoom`: browser tabs are native webviews in the desktop app; the React web client cannot open one, so there is no web frame to compare
- `browser.annotation-menus`: browser tabs are native webviews in the desktop app; the React web client cannot open one, so there is no web frame to compare
- `browser.tab-badge`: browser tabs are native webviews in the desktop app; the React web client cannot open one, so there is no web frame to compare
- `settings.app`: not run
- `settings.app-preferences`: not run
- `settings.app-terminal`: not run
- `settings.app-terminal-profiles`: not run
- `settings.app-ai-agents`: not run
- `settings.app-subagents`: not run
- `settings.app-skills`: not run
- `settings.app-provider`: not run
- `settings.app-mcp-servers`: not run
- `settings.app-browser`: not run
- `settings.app-comu`: not run
- `settings.app-troupe-mcp`: not run
- `settings.app-experimental`: not run
- `settings.app-shortcuts`: not run
- `settings.app-about`: not run
- `settings.about-export-log`: Export (Save as…, Save to Downloads) is drawn only in the desktop app
- `settings.app-updates`: the version card and Updates are desktop-only (the web client updates with its server)
- `settings.project-shell`: not run
- `settings.project-env-vars`: not run
- `settings.project-symlinks`: not run
- `settings.project-provider`: not run
- `settings.project-browser`: not run
- `settings.project-comu`: not run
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
- `settings.claude-remove-account`: not run
- `settings.codex-remove-account`: not run
- `settings.auto-switch-risk`: not run
- `settings.antigravity-account-menu`: needs an Antigravity agent signed in with accounts, which the seeded world does not hold
- `settings.antigravity-remove-account`: needs an Antigravity agent signed in with accounts, which the seeded world does not hold
- `settings.antigravity-sign-in`: starts a real Antigravity sign-in, which needs the Antigravity CLI and the network
- `settings.claude-sign-in`: starts a real Claude sign-in, which needs the claude CLI and the network
- `settings.codex-sign-in`: starts a real Codex sign-in, which needs the codex CLI and the network
- `settings.remote-access-add-device`: not run
- `settings.remote-access-setup`: not run
- `settings.remote-access-device-confirms`: needs an approved paired device; the seeded host has none
- `device-trust.paired-devices`: not run
- `device-trust.device-approval`: not run
- `device-trust.device-approval-on`: not run
- `device-trust.new-device-notice`: device.enrolled goes only to host-local or approved full-control sockets, and only after a connectGrant from a linked Troupe Connect issuer; the seeded host is unlinked and its matrix clients are view-only browsers (remote writes off, no host-local proof); covered by React use-new-device-notice.test.tsx and Rune settings_remote_access_approval_tests.rs
- `device-trust.view-only-banner`: shows only on a view-only device that opened this computer through Troupe Connect with an open change request; the seeded matrix clients sign in with the host token; covered by React DeviceChangesBanner.test.tsx and Rune device_trust_changes_tests.rs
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
- `automations.picker`: not run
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
- `notes.panel`: not run
- `shell.not-found`: not run
- `shell.canvas`: not run
- `shell.canvas-unsaved`: opens only when a canvas fails to save as its project closes; the seeded host saves it
- `shell.browser`: browser tabs are native webviews in the desktop app; the web client cannot open one
- `browser.offline`: the offline page is inside a browser tab; the React web client cannot open one (native webview), so rune-web has no reference frame
- `shell.gate-web-token-gate-screen`: the matrix signs every client in with the seeded token, so the token gate never shows
- `shell.gate-server-setup-wizard`: shows only in the desktop app before a server is configured
- `shell.gate-restarting-screen`: shows only while the desktop app restarts its server
- `shell.gate-remote-policy-off-screen`: shows only when the server answers a remote device with REMOTE_POLICY_OFF; the matrix client connects over loopback, which the policy never gates
- `shell.gate-error-fallback`: shows only after the renderer throws, which no seeded step causes
- `shell.gate-onboarding`: shows only on a first run with no projects; the seeded world has four
- `notifications.push-move-confirm`: opens only when push notifications are already registered with another saved host; the seeded device has no push registration
- `notifications.push`: not run
