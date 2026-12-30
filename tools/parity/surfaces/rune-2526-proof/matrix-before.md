# Parity matrix: rune-web against react (/home/user/troupe/dist-web), desktop profile

Surfaces: 182 (ported 0, needs-review 39, partial 0, broken 5, blocked 73, unverified 65, pending-unit 0).
Zero difference on every step: exact 0 of 182, perceptual 0 of 182.

| Score | All surfaces | Measured surfaces only |
| --- | ---: | ---: |
| Unweighted | 0.0% | 0.0% |
| Usage-weighted | 0.0% | 0.0% |

## By area

| Area | Weight | Surfaces | Ported | Needs review | Partial | Broken | Not measured | Area score |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| chat | 17 | 31 | 0 | 1 | 0 | 0 | 30 | 0.0% |
| composer | 14 | 4 | 0 | 3 | 0 | 0 | 1 | 0.0% |
| terminal | 14 | 9 | 0 | 1 | 0 | 0 | 8 | 0.0% |
| rail | 9 | 22 | 0 | 8 | 0 | 2 | 12 | 0.0% |
| git | 9 | 14 | 0 | 11 | 0 | 1 | 2 | 0.0% |
| explorer | 7 | 5 | 0 | 0 | 0 | 0 | 5 | 0.0% |
| editor | 7 | 6 | 0 | 0 | 0 | 0 | 6 | 0.0% |
| settings | 4 | 42 | 0 | 5 | 0 | 2 | 35 | 0.0% |
| palette | 3 | 1 | 0 | 1 | 0 | 0 | 0 | 0.0% |
| theme | 2 | 1 | 0 | 1 | 0 | 0 | 0 | 0.0% |
| shortcuts | 1 | 1 | 0 | 1 | 0 | 0 | 0 | 0.0% |
| dialogs | 1 | 10 | 0 | 2 | 0 | 0 | 8 | 0.0% |
| automations | 1 | 9 | 0 | 0 | 0 | 0 | 9 | 0.0% |
| github | 1 | 8 | 0 | 1 | 0 | 0 | 7 | 0.0% |
| browser | 1 | 1 | 0 | 0 | 0 | 0 | 1 | 0.0% |
| remote | 0.5 | 1 | 0 | 0 | 0 | 0 | 1 | 0.0% |
| ssh | 0.5 | 11 | 0 | 0 | 0 | 0 | 11 | 0.0% |
| snapshots | 0.5 | 4 | 0 | 4 | 0 | 0 | 0 | 0.0% |
| canvas | 0.5 | 2 | 0 | 0 | 0 | 0 | 2 | 0.0% |

## Surfaces

Status is `ported` only when no step differs perceptually, or when a review in `tools/parity/reviews.ts` covers the difference (marked reviewed). Any other difference reads `needs-review`. Reference and candidate count passed actions plus checks over the total. Mismatch is exact / perceptual for the last step, over the full frame (1280x800 on desktop, 390x844 on the phone) and over the region the surface names. Text, icons and boxes are the perceptual mismatch within the pixels of each part, over the region when there is one. Max exact and max perceptual are the most mismatched pixels in the full frame of any step.

| Surface | Area | Status | Reference | Candidate | Full | Region | Text | Icons | Boxes | Max exact px | Max perceptual px |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `rail.project-list` Project list and switching | rail | needs-review | 9/9 | 9/9 | 1.9% / 0.64% | 2.4% / 0.42% | 6.76% | 5.26% | 0.00% | 21276 | 7338 |
| `rail.project-menu` Project context menu | rail | needs-review | 6/6 | 6/6 | 3.2% / 1.08% | 10.7% / 5.50% | 28.09% | 23.47% | 0.64% | 33177 | 11085 |
| `rail.archived-project-menu` Archived project context menu | rail | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `rail.project-colour` Project colour picker | rail | needs-review | 5/5 | 5/5 | 3.3% / 0.72% |  | 8.68% | 6.44% | 0.24% | 34016 | 7409 |
| `rail.project-settings` Project settings: General | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.delete-project` Delete project confirm | rail | needs-review | 6/6 | 6/6 | 87.9% / 0.04% |  | 0.54% | 1.00% | 0.00% | 899646 | 7338 |
| `rail.delete-group` Delete group confirm | rail | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `rail.group-menu` Group context menu | rail | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `rail.new-project` Add project menu and new project modal | rail | needs-review | 7/7 | 7/7 | 77.4% / 0.88% |  | 7.13% | 2.20% | 0.16% | 792578 | 9043 |
| `rail.new-project-modal` New project modal | rail | needs-review | 5/5 | 5/5 | 77.4% / 0.88% |  | 7.13% | 2.20% | 0.16% | 792578 | 9043 |
| `rail.directory-picker` Directory picker (web Browse) | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.new-group` New group modal | rail | needs-review | 5/5 | 5/5 | 87.7% / 0.42% |  | 4.63% | 1.72% | 0.12% | 897802 | 7338 |
| `rail.new-worktree` New worktree modal | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.project-busy` Project busy confirm | rail | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `rail.chat-menu` Chat row menu | rail | broken | 5/5 | 3/5 | 31.4% / 2.55% |  | 7.92% | 21.10% | 1.99% | 321740 | 26155 |
| `rail.collapse` Collapse the rail | rail | broken | 4/4 | 3/4 | 1.9% / 0.78% |  | 10.31% | 9.57% | 0.32% | 21276 | 8007 |
| `rail.project-card` Project card on hover (collapsed rail) | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.chat-peek` Collapsed-rail chat peek | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.quick-chats-peek` Quick chats peek | rail | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `rail.quick-chat-delete` Delete quick chat confirm | rail | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `rail.worktree-switcher` Worktree switcher popover | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `rail.worktree-row-menu` Worktree row context menu | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.transcript` Open a chat: transcript, tool cards, result | chat | needs-review | 7/7 | 7/7 | 14.6% / 2.18% | 20.4% / 2.65% | 19.65% | 16.70% | 0.77% | 149851 | 22353 |
| `chat.agent-launcher` Agent and model menu | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `chat.table-zoom` Markdown table full screen | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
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
| `composer.mention` Mention menu (@) | composer | needs-review | 6/6 | 6/6 | 5.4% / 0.82% |  | 6.31% | 7.74% | 0.43% | 55297 | 8391 |
| `composer.slash` Slash command menu (/) | composer | needs-review | 6/6 | 6/6 | 5.3% / 0.80% |  | 6.44% | 7.42% | 0.42% | 54288 | 8242 |
| `composer.add-menu` Add to chat menu | composer | needs-review | 5/5 | 5/5 | 2.5% / 0.78% |  | 9.34% | 7.21% | 0.23% | 25266 | 7993 |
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
| `git.changes` Changes panel: staged, unstaged, untracked, history | git | needs-review | 7/7 | 7/7 | 4.2% / 1.51% |  | 10.29% | 9.62% | 0.40% | 42709 | 15505 |
| `git.diff` Diff view of an unstaged file | git | needs-review | 6/6 | 6/6 | 48.9% / 1.55% |  | 10.64% | 12.23% | 0.55% | 501061 | 15877 |
| `git.branch-menu` Branch menu | git | needs-review | 7/7 | 7/7 | 6.7% / 1.63% |  | 10.77% | 9.50% | 0.46% | 68565 | 16661 |
| `git.create-branch` Create branch dialog | git | needs-review | 9/9 | 9/9 | 91.6% / 0.46% |  | 2.93% | 0.56% | 0.13% | 937713 | 16661 |
| `git.switch-with-changes` Uncommitted changes on branch switch | git | needs-review | 10/10 | 10/10 | 89.9% / 1.03% |  | 6.85% | 2.67% | 0.21% | 920720 | 16661 |
| `git.amend-pushed` Amend a pushed commit confirm | git | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `git.discard-confirm` Discard changes confirm | git | needs-review | 7/7 | 7/7 | 86.1% / 0.04% |  | 0.27% | 0.70% | 0.00% | 881827 | 15505 |
| `git.stash-menu` Stash menu | git | needs-review | 7/7 | 7/7 | 4.3% / 1.49% |  | 10.00% | 9.50% | 0.40% | 44500 | 15505 |
| `git.stash-dialog` Stash changes dialog | git | broken | 9/9 | 8/9 | 90.3% / 0.56% |  | 2.98% | 1.56% | 0.23% | 924873 | 15505 |
| `git.history` Git history in the main panel | git | needs-review | 8/8 | 8/8 | 8.7% / 2.13% |  | 12.37% | 10.58% | 0.76% | 88833 | 21846 |
| `git.history-scope` History scope menu | git | needs-review | 10/10 | 10/10 | 9.1% / 2.06% |  | 12.01% | 10.62% | 0.69% | 92771 | 21846 |
| `git.history-author` History author menu | git | needs-review | 10/10 | 10/10 | 9.5% / 2.19% |  | 12.59% | 10.47% | 0.77% | 97704 | 22428 |
| `git.commit-diff` Commit diff from history | git | needs-review | 10/10 | 10/10 | 49.1% / 1.48% |  | 10.90% | 12.66% | 0.44% | 502279 | 21846 |
| `git.pane` Git tab in a pane | git | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.new-tab-menu` New tab menu | terminal | needs-review | 4/4 | 4/4 | 4.0% / 0.99% |  | 9.80% | 6.80% | 0.42% | 41425 | 10151 |
| `terminal.open` Open a terminal from the tool strip | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.context-menu` Terminal context menu | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.strip-shells` Tool strip shell menu | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.close-confirm` Close terminal confirm | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.tab-menu` Tab context menu | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.close-tabs` Close tabs confirm | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.command-history` Command history | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `terminal.command-history-clear` Clear command history confirm | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `theme.picker` Colour theme picker | theme | needs-review | 5/5 | 5/5 | 31.5% / 1.65% |  | 13.07% | 6.31% | 0.53% | 322781 | 16858 |
| `shortcuts.menu` Keyboard shortcuts menu | shortcuts | needs-review | 5/5 | 5/5 | 79.7% / 1.28% |  | 10.94% | 3.00% | 0.27% | 816475 | 13099 |
| `palette.open` Command palette from Search | palette | needs-review | 5/5 | 5/5 | 77.8% / 1.59% |  | 8.72% | 5.35% | 0.41% | 796885 | 16314 |
| `dialogs.report-bug` Report a bug dialog | dialogs | needs-review | 4/4 | 4/4 | 87.6% / 2.52% |  | 8.69% | 7.11% | 1.57% | 896792 | 25816 |
| `dialogs.text-context-menu` Text field context menu | dialogs | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `dialogs.external-link` Open external link confirm | dialogs | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `dialogs.whats-new` What's new after an update | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `remote.access` Remote agent access popover | remote | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app` App preferences: Preferences | settings | needs-review | 5/5 | 5/5 | 18.1% / 3.11% |  | 10.30% | 9.59% | 1.82% | 185334 | 31872 |
| `settings.app-preferences` App preferences: Preferences | settings | needs-review | 7/7 | 7/7 | 18.1% / 3.11% |  | 10.30% | 9.59% | 1.82% | 185334 | 31872 |
| `settings.app-terminal` App preferences: Terminal | settings | broken | 7/7 | 6/7 | 22.8% / 3.78% |  | 13.58% | 8.36% | 2.40% | 233165 | 38681 |
| `settings.app-terminal-profiles` App preferences: Profiles | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-ai-agents` App preferences: Agents | settings | broken | 7/7 | 6/7 | 29.6% / 3.85% |  | 12.65% | 11.66% | 1.62% | 302662 | 39470 |
| `settings.app-subagents` App preferences: Sub-agents | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-skills` App preferences: Skills | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-provider` App preferences: Accounts | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-mcp-servers` App preferences: MCP servers | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-browser` App preferences: Browser | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `settings.app-troupe-mcp` App preferences: Troupe MCP | settings | needs-review | 7/7 | 7/7 | 27.7% / 3.03% |  | 10.47% | 7.66% | 1.64% | 283741 | 31872 |
| `settings.app-shortcuts` App preferences: Keyboard shortcuts | settings | needs-review | 7/7 | 7/7 | 18.9% / 2.31% |  | 8.64% | 6.01% | 1.29% | 193987 | 31872 |
| `settings.app-about` App preferences: About | settings | needs-review | 7/7 | 7/7 | 36.9% / 3.55% |  | 11.54% | 6.63% | 2.13% | 377783 | 36335 |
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
| `snapshots.page` Workspace snapshots page | snapshots | needs-review | 3/3 | 3/3 | 11.5% / 0.75% |  | 14.52% | 12.67% | 0.26% | 117982 | 7652 |
| `snapshots.create` Create snapshot dialog | snapshots | needs-review | 5/5 | 5/5 | 81.2% / 0.69% |  | 6.00% | 1.40% | 0.20% | 830989 | 7652 |
| `snapshots.delete` Delete snapshot confirm | snapshots | needs-review | 5/5 | 5/5 | 84.5% / 0.63% |  | 8.61% | 2.96% | 0.24% | 865776 | 7652 |
| `snapshots.restore` Restore snapshot confirm | snapshots | needs-review | 5/5 | 5/5 | 83.0% / 0.59% |  | 8.03% | 3.04% | 0.18% | 850073 | 7652 |
| `automations.list` Automations list | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `automations.detail` Automation detail | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `automations.delete` Delete automation confirm | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `automations.secrets` Automation secrets dialog | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `automations.editor` Automation canvas editor with the inspector | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `automations.discard` Discard unsaved automation changes confirm | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `automations.template-suggestions` Template field suggestions | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `automations.picker` Inspector picker field | automations | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `automations.add-node` Add a step menu | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `github.panel` GitHub side panel on a project without a GitHub remote | github | needs-review | 5/5 | 5/5 | 2.7% / 0.94% |  | 11.06% | 8.71% | 0.23% | 27993 | 9671 |
| `github.item` GitHub issue or pull request tab | github | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `github.choice-menu` GitHub choice menu | github | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `github.handoff` GitHub hand-off dialog | github | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `github.item-menu` GitHub item actions menu | github | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `github.item-state-menu` GitHub item state menu | github | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `github.merge-confirm` Merge pull request confirm | github | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `github.picker` GitHub picker popover | github | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.dashboard` Workspace dashboard | rail | needs-review | 2/2 | 2/2 | 2.1% / 0.72% |  | 8.86% | 6.38% | 0.23% | 21276 | 7338 |
| `shell.chat-route` Chat route opened from its rail row | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `shell.not-found` Page not found | dialogs | needs-review | 2/2 | 2/2 | 0.4% / 0.02% |  | 1.27% | 0.00% | 0.00% | 3726 | 191 |
| `shell.canvas` Design canvas tab | canvas | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `shell.canvas-unsaved` Canvas not saved on close | canvas | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.browser` Browser tab | browser | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.gate-web-token-gate-screen` Web access token gate | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.gate-server-setup-wizard` Server setup wizard | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.gate-restarting-screen` Restarting screen | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.gate-error-fallback` Crash screen | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `shell.gate-onboarding` First-run onboarding | dialogs | blocked | n/a | n/a |  |  |  |  |  |  |  |

## Differences

- `rail.project-list` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `rail.project-list` `b-switch-beta`: 6578 px in the 1243x783 region at 22,17 (text 7.93%, icons 5.89%, boxes 0.23%)
- `rail.project-menu` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `rail.project-menu` `b-menu`: 11085 px in the 1250x783 region at 22,17 (text 12.11%, icons 9.75%, boxes 0.27%)
- `rail.project-colour` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `rail.project-colour` `b-picker`: 7409 px in the 1250x783 region at 22,17 (text 8.68%, icons 6.44%, boxes 0.24%)
- `rail.delete-project` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `rail.delete-project` `b-confirm`: 428 px in the 1249x446 region at 23,16 (text 0.54%, icons 1.00%, boxes 0.00%)
- `rail.new-project` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `rail.new-project` `b-menu`: 8454 px in the 1250x783 region at 22,17 (text 10.13%, icons 7.32%, boxes 0.24%)
- `rail.new-project` `c-modal`: 9043 px in the 1249x577 region at 23,16 (text 7.13%, icons 2.20%, boxes 0.16%)
- `rail.new-project-modal` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `rail.new-project-modal` `b-modal`: 9043 px in the 1249x577 region at 23,16 (text 7.13%, icons 2.20%, boxes 0.16%)
- `rail.new-group` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `rail.new-group` `b-modal`: 4314 px in the 1249x481 region at 23,16 (text 4.63%, icons 1.72%, boxes 0.12%)
- `rail.chat-menu` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `rail.chat-menu` `b-menu`: 26155 px in the 1263x794 region at 9,6 (text 7.92%, icons 21.10%, boxes 1.99%)
- `rail.collapse` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `rail.collapse` `b-collapsed`: 8007 px in the 1252x783 region at 20,17 (text 10.31%, icons 9.57%, boxes 0.32%)
- `chat.transcript` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `chat.transcript` `b-open`: 22353 px in the 1263x792 region at 9,8 (text 16.33%, icons 11.79%, boxes 0.64%)
- `composer.mention` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `composer.mention` `b-menu`: 8391 px in the 1250x783 region at 22,17 (text 6.31%, icons 7.74%, boxes 0.43%)
- `composer.slash` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `composer.slash` `b-menu`: 8242 px in the 1250x783 region at 22,17 (text 6.44%, icons 7.42%, boxes 0.42%)
- `composer.add-menu` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `composer.add-menu` `b-menu`: 7993 px in the 1250x783 region at 22,17 (text 9.34%, icons 7.21%, boxes 0.23%)
- `git.changes` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `git.changes` `b-changes`: 15505 px in the 1250x784 region at 22,16 (text 10.29%, icons 9.62%, boxes 0.40%)
- `git.diff` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `git.diff` `b-changes`: 15505 px in the 1250x784 region at 22,16 (text 10.29%, icons 9.62%, boxes 0.40%)
- `git.diff` `c-diff`: 15877 px in the 1250x792 region at 22,8 (text 10.64%, icons 12.23%, boxes 0.55%)
- `git.branch-menu` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `git.branch-menu` `b-changes`: 15505 px in the 1250x784 region at 22,16 (text 10.29%, icons 9.62%, boxes 0.40%)
- `git.branch-menu` `c-menu`: 16661 px in the 1255x784 region at 22,16 (text 10.77%, icons 9.50%, boxes 0.46%)
- `git.create-branch` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `git.create-branch` `b-changes`: 15505 px in the 1250x784 region at 22,16 (text 10.29%, icons 9.62%, boxes 0.40%)
- `git.create-branch` `c-menu`: 16661 px in the 1255x784 region at 22,16 (text 10.77%, icons 9.50%, boxes 0.46%)
- `git.create-branch` `d-dialog`: 4744 px in the 424x198 region at 428,301 (text 2.93%, icons 0.56%, boxes 0.13%)
- `git.switch-with-changes` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `git.switch-with-changes` `b-changes`: 15505 px in the 1250x784 region at 22,16 (text 10.29%, icons 9.62%, boxes 0.40%)
- `git.switch-with-changes` `c-menu`: 16661 px in the 1255x784 region at 22,16 (text 10.77%, icons 9.50%, boxes 0.46%)
- `git.switch-with-changes` `d-dialog`: 10562 px in the 423x264 region at 430,268 (text 6.85%, icons 2.67%, boxes 0.21%)
- `git.discard-confirm` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `git.discard-confirm` `b-changes`: 15505 px in the 1250x784 region at 22,16 (text 10.29%, icons 9.62%, boxes 0.40%)
- `git.discard-confirm` `c-confirm`: 395 px in the 773x446 region at 23,16 (text 0.27%, icons 0.70%, boxes 0.00%)
- `git.stash-menu` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `git.stash-menu` `b-changes`: 15505 px in the 1250x784 region at 22,16 (text 10.29%, icons 9.62%, boxes 0.40%)
- `git.stash-menu` `c-menu`: 15223 px in the 1250x784 region at 22,16 (text 10.00%, icons 9.50%, boxes 0.40%)
- `git.stash-dialog` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `git.stash-dialog` `b-changes`: 15505 px in the 1250x784 region at 22,16 (text 10.29%, icons 9.62%, boxes 0.40%)
- `git.stash-dialog` `c-menu`: 15223 px in the 1250x784 region at 22,16 (text 10.00%, icons 9.50%, boxes 0.40%)
- `git.stash-dialog` `d-dialog`: 5757 px in the 424x230 region at 428,285 (text 2.98%, icons 1.56%, boxes 0.23%)
- `git.history` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `git.history` `b-changes`: 15505 px in the 1250x784 region at 22,16 (text 10.29%, icons 9.62%, boxes 0.40%)
- `git.history` `c-history`: 21846 px in the 1250x792 region at 22,8 (text 12.37%, icons 10.58%, boxes 0.76%)
- `git.history-scope` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `git.history-scope` `b-changes`: 15505 px in the 1250x784 region at 22,16 (text 10.29%, icons 9.62%, boxes 0.40%)
- `git.history-scope` `c-history`: 21846 px in the 1250x792 region at 22,8 (text 12.37%, icons 10.58%, boxes 0.76%)
- `git.history-scope` `d-menu`: 21118 px in the 1250x792 region at 22,8 (text 12.01%, icons 10.62%, boxes 0.69%)
- `git.history-author` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `git.history-author` `b-changes`: 15505 px in the 1250x784 region at 22,16 (text 10.29%, icons 9.62%, boxes 0.40%)
- `git.history-author` `c-history`: 21846 px in the 1250x792 region at 22,8 (text 12.37%, icons 10.58%, boxes 0.76%)
- `git.history-author` `d-menu`: 22428 px in the 1250x792 region at 22,8 (text 12.59%, icons 10.47%, boxes 0.77%)
- `git.commit-diff` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `git.commit-diff` `b-changes`: 15505 px in the 1250x784 region at 22,16 (text 10.29%, icons 9.62%, boxes 0.40%)
- `git.commit-diff` `c-history`: 21846 px in the 1250x792 region at 22,8 (text 12.37%, icons 10.58%, boxes 0.76%)
- `git.commit-diff` `d-diff`: 15117 px in the 1250x792 region at 22,8 (text 10.90%, icons 12.66%, boxes 0.44%)
- `terminal.new-tab-menu` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `terminal.new-tab-menu` `b-menu`: 10151 px in the 1255x783 region at 22,17 (text 9.80%, icons 6.80%, boxes 0.42%)
- `theme.picker` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `theme.picker` `b-picker`: 16858 px in the 1250x765 region at 22,17 (text 13.07%, icons 6.31%, boxes 0.53%)
- `shortcuts.menu` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `shortcuts.menu` `b-menu`: 13099 px in the 1253x765 region at 21,14 (text 10.94%, icons 3.00%, boxes 0.27%)
- `palette.open` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `palette.open` `b-open`: 16314 px in the 1253x765 region at 21,14 (text 8.72%, icons 5.35%, boxes 0.41%)
- `dialogs.report-bug` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `dialogs.report-bug` `b-dialog`: 25816 px in the 560x516 region at 360,142 (text 8.69%, icons 7.11%, boxes 1.57%)
- `settings.app` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `settings.app` `b-preferences`: 31872 px in the 1219x688 region at 21,27 (text 10.30%, icons 9.59%, boxes 1.82%)
- `settings.app-preferences` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `settings.app-preferences` `b-preferences`: 31872 px in the 1219x688 region at 21,27 (text 10.30%, icons 9.59%, boxes 1.82%)
- `settings.app-preferences` `c-page`: 31872 px in the 1219x688 region at 21,27 (text 10.30%, icons 9.59%, boxes 1.82%)
- `settings.app-terminal` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `settings.app-terminal` `b-preferences`: 31872 px in the 1219x688 region at 21,27 (text 10.30%, icons 9.59%, boxes 1.82%)
- `settings.app-terminal` `c-page`: 38681 px in the 1219x680 region at 21,27 (text 13.58%, icons 8.36%, boxes 2.40%)
- `settings.app-ai-agents` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `settings.app-ai-agents` `b-preferences`: 31872 px in the 1219x688 region at 21,27 (text 10.30%, icons 9.59%, boxes 1.82%)
- `settings.app-ai-agents` `c-page`: 39470 px in the 1219x769 region at 21,27 (text 12.65%, icons 11.66%, boxes 1.62%)
- `settings.app-troupe-mcp` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `settings.app-troupe-mcp` `b-preferences`: 31872 px in the 1219x688 region at 21,27 (text 10.30%, icons 9.59%, boxes 1.82%)
- `settings.app-troupe-mcp` `c-page`: 31012 px in the 1219x636 region at 21,27 (text 10.47%, icons 7.66%, boxes 1.64%)
- `settings.app-shortcuts` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `settings.app-shortcuts` `b-preferences`: 31872 px in the 1219x688 region at 21,27 (text 10.30%, icons 9.59%, boxes 1.82%)
- `settings.app-shortcuts` `c-page`: 23691 px in the 1219x773 region at 21,27 (text 8.64%, icons 6.01%, boxes 1.29%)
- `settings.app-about` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `settings.app-about` `b-preferences`: 31872 px in the 1219x688 region at 21,27 (text 10.30%, icons 9.59%, boxes 1.82%)
- `settings.app-about` `c-page`: 36335 px in the 1219x772 region at 21,28 (text 11.54%, icons 6.63%, boxes 2.13%)
- `snapshots.page` `a-list`: 7652 px in the 1250x783 region at 22,17 (text 14.52%, icons 12.67%, boxes 0.26%)
- `snapshots.create` `a-list`: 7652 px in the 1250x783 region at 22,17 (text 14.52%, icons 12.67%, boxes 0.26%)
- `snapshots.create` `b-modal`: 7114 px in the 1249x539 region at 23,16 (text 6.00%, icons 1.40%, boxes 0.20%)
- `snapshots.delete` `a-list`: 7652 px in the 1250x783 region at 22,17 (text 14.52%, icons 12.67%, boxes 0.26%)
- `snapshots.delete` `b-modal`: 6468 px in the 1249x490 region at 23,16 (text 8.61%, icons 2.96%, boxes 0.24%)
- `snapshots.restore` `a-list`: 7652 px in the 1250x783 region at 22,17 (text 14.52%, icons 12.67%, boxes 0.26%)
- `snapshots.restore` `b-modal`: 6056 px in the 1249x502 region at 23,16 (text 8.03%, icons 3.04%, boxes 0.18%)
- `github.panel` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `github.panel` `b-panel`: 9671 px in the 1251x783 region at 22,17 (text 11.06%, icons 8.71%, boxes 0.23%)
- `shell.dashboard` `a-dashboard`: 7338 px in the 1250x783 region at 22,17 (text 8.86%, icons 6.38%, boxes 0.23%)
- `shell.not-found` `a-not-found`: 191 px in the 162x155 region at 559,327 (text 1.27%, icons 0.00%, boxes 0.00%)

## Flakes

| Surface | Attempt | Cause | Final status |
| --- | ---: | --- | --- |
| `rail.chat-menu` | 0 | candidate: present "Copy chat ID" failed after 15062 ms | broken |
| `rail.chat-menu` | 1 | candidate: present "Copy chat ID" failed after 15035 ms | broken |
| `rail.collapse` | 0 | candidate: gone "Automations" failed after 6119 ms | broken |
| `rail.collapse` | 1 | candidate: gone "Automations" failed after 6014 ms | broken |
| `git.stash-dialog` | 0 | candidate: present "WIP on current branch..." failed after 15012 ms | broken |
| `git.stash-dialog` | 1 | candidate: present "WIP on current branch..." failed after 15103 ms | broken |
| `settings.app-terminal` | 0 | candidate: present "How terminals draw text, and what new terminals start with." failed after 15133 ms | broken |
| `settings.app-terminal` | 1 | candidate: present "How terminals draw text, and what new terminals start with." failed after 15010 ms | broken |
| `settings.app-ai-agents` | 0 | candidate: present "The agents Troupe can start, and how long their chats may run." failed after 15020 ms | broken |
| `settings.app-ai-agents` | 1 | candidate: present "The agents Troupe can start, and how long their chats may run." failed after 15012 ms | broken |

## Driven interactions and literal results

- `rail.project-list`:
  - `a-dashboard`: present "alpha": reference pass 159 ms, candidate pass 20 ms; present "beta": reference pass 27 ms, candidate pass 12 ms; present "gamma": reference pass 11 ms, candidate pass 37 ms; present "delta": reference pass 17 ms, candidate pass 18 ms; present "What should we do in alpha?": reference pass 18 ms, candidate pass 8 ms; present "Chat Scenario Agent": reference pass 14 ms, candidate pass 14 ms
  - `b-switch-beta`: click #project-item-matrix-beta (reference ok; candidate ok via recorded-point); present "What should we do in beta?": reference pass 3 ms, candidate pass 2 ms; present "Chat Scenario Agent": reference pass 306 ms, candidate pass 1 ms
- `rail.project-menu`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 140 ms, candidate pass 13 ms; present "Chat Scenario Agent": reference pass 275 ms, candidate pass 1 ms
  - `b-menu`: right-click #project-item-matrix-beta (reference ok; candidate ok via recorded-point); present "Rename": reference pass 2 ms, candidate pass 2 ms; present "Change color": reference pass 1 ms, candidate pass 1 ms; present "Move to group": reference pass 1 ms, candidate pass 1 ms
- `rail.archived-project-menu`: needs an archived project, which the seeded world does not hold
- `rail.project-colour`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 150 ms, candidate pass 2 ms; present "Chat Scenario Agent": reference pass 220 ms, candidate pass 4 ms
  - `b-picker`: right-click #project-item-matrix-beta (reference ok; candidate ok via recorded-point); click "Change color" (reference ok; candidate ok via text); present "Select Color": reference pass 2 ms, candidate pass 2 ms
- `rail.project-settings`: not run
- `rail.delete-project`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 159 ms, candidate pass 6 ms; present "Chat Scenario Agent": reference pass 184 ms, candidate pass 2 ms
  - `b-confirm`: right-click #project-item-matrix-beta (reference ok; candidate ok via recorded-point); click [Delete] (reference ok; candidate ok via text); present "Delete Project": reference pass 4 ms, candidate pass 2 ms; present "Are you sure you want to delete "beta"?": reference pass 5 ms, candidate pass 1 ms
- `rail.delete-group`: needs a project group, which the seeded world does not hold (seeding groups is a follow-up)
- `rail.group-menu`: needs a project group, which the seeded world does not hold (seeding groups is a follow-up)
- `rail.new-project`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 222 ms, candidate pass 5 ms; present "Chat Scenario Agent": reference pass 178 ms, candidate pass 3 ms
  - `b-menu`: click [Add project or folder group] (reference ok; candidate ok via text); present "New project": reference pass 2 ms, candidate pass 3 ms
  - `c-modal`: click "New project" (reference ok; candidate ok via text); present "Create New Project": reference pass 2 ms, candidate pass 2 ms; present "Root Directory": reference pass 1 ms, candidate pass 1 ms
- `rail.new-project-modal`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 101 ms, candidate pass 12 ms; present "Chat Scenario Agent": reference pass 392 ms, candidate pass 20 ms
  - `b-modal`: click [Add project or folder group] (reference ok; candidate ok via text); click #header-new-project (reference ok; candidate ok via recorded-point); present "Create New Project": reference pass 2 ms, candidate pass 786 ms
- `rail.directory-picker`: not run
- `rail.new-group`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 156 ms, candidate pass 19 ms; present "Chat Scenario Agent": reference pass 273 ms, candidate pass 8 ms
  - `b-modal`: click [Add project or folder group] (reference ok; candidate ok via text); click #header-new-group (reference ok; candidate ok via recorded-point); present "Create New Group": reference pass 2 ms, candidate pass 2 ms
- `rail.new-worktree`: not run
- `rail.project-busy`: opens only when the host refuses a delete or archive because a process is running
- `rail.chat-menu`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 216 ms, candidate pass 12 ms; present "Chat Scenario Agent": reference pass 195 ms, candidate pass 13 ms
  - `b-menu`: click button[aria-label^="More actions for How does"] (reference ok; candidate ok via recorded-point); present "Copy chat ID": reference pass 2 ms, candidate FAIL 15124 ms; present "Delete chat": reference pass 1 ms, candidate FAIL 15141 ms
- `rail.collapse`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 223 ms, candidate pass 22 ms; present "Chat Scenario Agent": reference pass 191 ms, candidate pass 21 ms
  - `b-collapsed`: click [Expand or collapse projects] (reference ok; candidate ok via text); gone "Automations": reference pass 2 ms, candidate FAIL 6154 ms
- `rail.project-card`: not run
- `rail.chat-peek`: not run
- `rail.quick-chats-peek`: needs a quick chat (a chat with no project), which the seeded world does not hold
- `rail.quick-chat-delete`: needs a quick chat (a chat with no project), which the seeded world does not hold
- `rail.worktree-switcher`: not run
- `rail.worktree-row-menu`: not run
- `chat.transcript`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 322 ms, candidate pass 19 ms; present "Chat Scenario Agent": reference pass 440 ms, candidate pass 28 ms
  - `b-open`: click "How does the web client decide which routes rend" (reference ok; candidate ok via text); wait 1500 ms (reference ok; candidate ok via none); present "Where else is the chat route parsed?": reference pass 3 ms, candidate pass 2 ms; present "One more place parses it": reference pass 2 ms, candidate pass 1 ms; gone "Scroll to latest": reference pass 1 ms, candidate pass 1 ms
- `chat.agent-launcher`: not run
- `chat.table-zoom`: not run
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
- `composer.mention`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 319 ms, candidate pass 14 ms; present "Chat Scenario Agent": reference pass 206 ms, candidate pass 12 ms
  - `b-menu`: click [contenteditable="true"], textarea (reference ok; candidate ok via recorded-point); type "@" (reference ok; candidate ok via key); present "Conversations": reference pass 1 ms, candidate pass 2 ms; present "Files and folders in alpha": reference pass 1 ms, candidate pass 1 ms
- `composer.slash`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 173 ms, candidate pass 24 ms; present "Chat Scenario Agent": reference pass 539 ms, candidate pass 19 ms
  - `b-menu`: click [contenteditable="true"], textarea (reference ok; candidate ok via recorded-point); type "/" (reference ok; candidate ok via key); present "Skills": reference pass 2 ms, candidate pass 2 ms; present "/matrix-review": reference pass 4 ms, candidate pass 1 ms
- `composer.add-menu`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 259 ms, candidate pass 16 ms; present "Chat Scenario Agent": reference pass 229 ms, candidate pass 6 ms
  - `b-menu`: click [Add to chat] (reference ok; candidate ok via text); present "Add files or photos": reference pass 1 ms, candidate pass 4 ms; present "Slash commands": reference pass 1 ms, candidate pass 5 ms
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
  - `a-dashboard`: present "What should we do in alpha?": reference pass 220 ms, candidate pass 22 ms; present "Chat Scenario Agent": reference pass 196 ms, candidate pass 5 ms
  - `b-changes`: click [Changes] (reference ok; candidate ok via text); present "app.ts": reference pass 2 ms, candidate pass 2 ms; present "README.md": reference pass 1 ms, candidate pass 1 ms; present "notes.txt": reference pass 1 ms, candidate pass 1 ms; present "link the guide": reference pass 1 ms, candidate pass 2 ms
- `git.diff`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 213 ms, candidate pass 18 ms; present "Chat Scenario Agent": reference pass 433 ms, candidate pass 34 ms
  - `b-changes`: click [Changes] (reference ok; candidate ok via text); present "README.md": reference pass 9 ms, candidate pass 2 ms
  - `c-diff`: click "README.md" (reference ok; candidate ok via text); present "An unstaged line.": reference pass 2 ms, candidate pass 1 ms
- `git.branch-menu`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 87 ms, candidate pass 24 ms; present "Chat Scenario Agent": reference pass 281 ms, candidate pass 26 ms
  - `b-changes`: click [Changes] (reference ok; candidate ok via text); present "README.md": reference pass 2 ms, candidate pass 2 ms; present "notes.txt": reference pass 1 ms, candidate pass 1 ms
  - `c-menu`: click [data-testid="side-panel-header"] button:has-text("main") (reference ok; candidate ok via recorded-point); present "Create new branch...": reference pass 5 ms, candidate pass 1 ms
- `git.create-branch`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 215 ms, candidate pass 26 ms; present "Chat Scenario Agent": reference pass 221 ms, candidate pass 17 ms
  - `b-changes`: click [Changes] (reference ok; candidate ok via text); present "README.md": reference pass 3 ms, candidate pass 6 ms; present "notes.txt": reference pass 1 ms, candidate pass 1 ms
  - `c-menu`: click [data-testid="side-panel-header"] button:has-text("main") (reference ok; candidate ok via recorded-point); present "Create new branch...": reference pass 2 ms, candidate pass 1 ms
  - `d-dialog`: click "Create new branch..." (reference ok; candidate ok via text); present "Create New Branch": reference pass 2 ms, candidate pass 2 ms
- `git.switch-with-changes`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 213 ms, candidate pass 26 ms; present "Chat Scenario Agent": reference pass 397 ms, candidate pass 8 ms
  - `b-changes`: click [Changes] (reference ok; candidate ok via text); present "README.md": reference pass 7 ms, candidate pass 4 ms; present "notes.txt": reference pass 1 ms, candidate pass 1 ms
  - `c-menu`: click [data-testid="side-panel-header"] button:has-text("main") (reference ok; candidate ok via recorded-point); present "feature/login": reference pass 2 ms, candidate pass 2 ms
  - `d-dialog`: click [feature/login] (reference ok; candidate ok via text); present "Uncommitted Changes": reference pass 2 ms, candidate pass 1 ms; present "Bring Changes:": reference pass 1 ms, candidate pass 1 ms
- `git.amend-pushed`: needs a pushed last commit; the seeded repo has no remote
- `git.discard-confirm`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 219 ms, candidate pass 14 ms; present "Chat Scenario Agent": reference pass 245 ms, candidate pass 8 ms
  - `b-changes`: click [Changes] (reference ok; candidate ok via text); present "README.md": reference pass 2 ms, candidate pass 1 ms; present "notes.txt": reference pass 1 ms, candidate pass 1 ms
  - `c-confirm`: click [Discard changes] (reference ok; candidate ok via text); present "Discard changes to "README.md"? This cannot be undone.": reference pass 3 ms, candidate pass 1 ms
- `git.stash-menu`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 213 ms, candidate pass 13 ms; present "Chat Scenario Agent": reference pass 183 ms, candidate pass 32 ms
  - `b-changes`: click [Changes] (reference ok; candidate ok via text); present "README.md": reference pass 6 ms, candidate pass 1 ms; present "notes.txt": reference pass 1 ms, candidate pass 1 ms
  - `c-menu`: click [Stash changes] (reference ok; candidate ok via text); present "Stash changes": reference pass 1 ms, candidate pass 2 ms
- `git.stash-dialog`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 134 ms, candidate pass 1 ms; present "Chat Scenario Agent": reference pass 187 ms, candidate pass 1 ms
  - `b-changes`: click [Changes] (reference ok; candidate ok via text); present "README.md": reference pass 2 ms, candidate pass 2 ms; present "notes.txt": reference pass 1 ms, candidate pass 1 ms
  - `c-menu`: click [Stash changes] (reference ok; candidate ok via text)
  - `d-dialog`: click [Stash changes] (reference ok; candidate ok via text); present "Stash Changes": reference pass 2 ms, candidate pass 2 ms; present "WIP on current branch...": reference pass 1 ms, candidate FAIL 15104 ms
- `git.history`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 76 ms, candidate pass 7 ms; present "Chat Scenario Agent": reference pass 236 ms, candidate pass 1 ms
  - `b-changes`: click [Changes] (reference ok; candidate ok via text); present "README.md": reference pass 2 ms, candidate pass 1 ms; present "notes.txt": reference pass 1 ms, candidate pass 1 ms
  - `c-history`: click button:has-text("View all") (reference ok; candidate ok via recorded-point); present "Any author": reference pass 2 ms, candidate pass 2 ms; present "initial commit": reference pass 1 ms, candidate pass 1 ms
- `git.history-scope`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 96 ms, candidate pass 4 ms; present "Chat Scenario Agent": reference pass 203 ms, candidate pass 4 ms
  - `b-changes`: click [Changes] (reference ok; candidate ok via text); present "README.md": reference pass 2 ms, candidate pass 2 ms; present "notes.txt": reference pass 2 ms, candidate pass 1 ms
  - `c-history`: click button:has-text("View all") (reference ok; candidate ok via recorded-point); present "Any author": reference pass 2 ms, candidate pass 4 ms; present "initial commit": reference pass 1 ms, candidate pass 2 ms
  - `d-menu`: click [Scope: All branches] (reference ok; candidate ok via text); present "Current branch": reference pass 2 ms, candidate pass 2 ms
- `git.history-author`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 104 ms, candidate pass 11 ms; present "Chat Scenario Agent": reference pass 278 ms, candidate pass 6 ms
  - `b-changes`: click [Changes] (reference ok; candidate ok via text); present "README.md": reference pass 3 ms, candidate pass 2 ms; present "notes.txt": reference pass 1 ms, candidate pass 1 ms
  - `c-history`: click button:has-text("View all") (reference ok; candidate ok via recorded-point); present "Any author": reference pass 2 ms, candidate pass 3 ms; present "initial commit": reference pass 1 ms, candidate pass 1 ms
  - `d-menu`: click [Filter by author] (reference ok; candidate ok via text); present "Matrix": reference pass 2 ms, candidate pass 4 ms
- `git.commit-diff`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 185 ms, candidate pass 6 ms; present "Chat Scenario Agent": reference pass 196 ms, candidate pass 4 ms
  - `b-changes`: click [Changes] (reference ok; candidate ok via text); present "README.md": reference pass 2 ms, candidate pass 2 ms; present "notes.txt": reference pass 1 ms, candidate pass 1 ms
  - `c-history`: click button:has-text("View all") (reference ok; candidate ok via recorded-point); present "Any author": reference pass 2 ms, candidate pass 2 ms; present "initial commit": reference pass 1 ms, candidate pass 1 ms
  - `d-diff`: click "Open diff" (reference ok; candidate ok via text); present "README.md": reference pass 2 ms, candidate pass 2 ms
- `git.pane`: opens only from the changed-files panel of a chat status chip, and the scripted agent changes no files
- `terminal.new-tab-menu`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 146 ms, candidate pass 2 ms; present "Chat Scenario Agent": reference pass 205 ms, candidate pass 7 ms
  - `b-menu`: click #new-tab-menu-trigger (reference ok; candidate ok via recorded-point); present "New terminal with": reference pass 2 ms, candidate pass 2 ms
- `terminal.open`: not run
- `terminal.context-menu`: not run
- `terminal.strip-shells`: not run
- `terminal.close-confirm`: not run
- `terminal.tab-menu`: not run
- `terminal.close-tabs`: not run
- `terminal.command-history`: not run
- `terminal.command-history-clear`: not run
- `theme.picker`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 84 ms, candidate pass 15 ms; present "Chat Scenario Agent": reference pass 252 ms, candidate pass 21 ms
  - `b-picker`: click [Color themes] (reference ok; candidate ok via text); present "Color Themes": reference pass 2 ms, candidate pass 2 ms; present "Catppuccin Light": reference pass 1 ms, candidate pass 2 ms
- `shortcuts.menu`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 30 ms, candidate pass 38 ms; present "Chat Scenario Agent": reference pass 290 ms, candidate pass 27 ms
  - `b-menu`: click [Open keyboard shortcuts menu] (reference ok; candidate ok via text); present "Shortcut Menu": reference pass 2 ms, candidate pass 2 ms; present "Command palette": reference pass 1 ms, candidate pass 1 ms
- `palette.open`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 111 ms, candidate pass 9 ms; present "Chat Scenario Agent": reference pass 223 ms, candidate pass 8 ms
  - `b-open`: click [Search] (reference ok; candidate ok via text); present "New Terminal": reference pass 2 ms, candidate pass 2 ms; present "Open a new shell in the active pane": reference pass 1 ms, candidate pass 1 ms
- `dialogs.report-bug`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 99 ms, candidate pass 12 ms; present "Chat Scenario Agent": reference pass 357 ms, candidate pass 15 ms
  - `b-dialog`: click [Report a bug] (reference ok; candidate ok via text); present "Report a bug": reference pass 3 ms, candidate pass 1 ms
- `dialogs.text-context-menu`: not run
- `dialogs.external-link`: not run
- `dialogs.whats-new`: opens once after the app updates to a newer version; the seeded world never updates
- `remote.access`: the shared-live host is desktop only; the web client shows its connection status in that slot
- `settings.app`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 106 ms, candidate pass 20 ms; present "Chat Scenario Agent": reference pass 297 ms, candidate pass 11 ms
  - `b-preferences`: click [Settings] (reference ok; candidate ok via text); present "Preferences": reference pass 48 ms, candidate pass 2 ms; present "Interface zoom": reference pass 2 ms, candidate pass 1 ms
- `settings.app-preferences`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 185 ms, candidate pass 13 ms; present "Chat Scenario Agent": reference pass 211 ms, candidate pass 15 ms
  - `b-preferences`: click [Settings] (reference ok; candidate ok via text); present "Preferences": reference pass 7 ms, candidate pass 2 ms; present "Interface zoom": reference pass 6 ms, candidate pass 1 ms
  - `c-page`: click [Preferences] (reference ok; candidate ok via text); present "How Troupe looks, when it notifies you, where links open and how files save.": reference pass 2 ms, candidate pass 2 ms
- `settings.app-terminal`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 135 ms, candidate pass 29 ms; present "Chat Scenario Agent": reference pass 253 ms, candidate pass 5 ms
  - `b-preferences`: click [Settings] (reference ok; candidate ok via text); present "Preferences": reference pass 7 ms, candidate pass 2 ms; present "Interface zoom": reference pass 5 ms, candidate pass 1 ms
  - `c-page`: click [Terminal] (reference ok; candidate ok via text); present "How terminals draw text, and what new terminals start with.": reference pass 2 ms, candidate FAIL 15129 ms
- `settings.app-terminal-profiles`: not run
- `settings.app-ai-agents`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 182 ms, candidate pass 20 ms; present "Chat Scenario Agent": reference pass 184 ms, candidate pass 11 ms
  - `b-preferences`: click [Settings] (reference ok; candidate ok via text); present "Preferences": reference pass 6 ms, candidate pass 2 ms; present "Interface zoom": reference pass 1 ms, candidate pass 1 ms
  - `c-page`: click [Agents] (reference ok; candidate ok via text); present "The agents Troupe can start, and how long their chats may run.": reference pass 3 ms, candidate FAIL 15144 ms
- `settings.app-subagents`: not run
- `settings.app-skills`: not run
- `settings.app-provider`: not run
- `settings.app-mcp-servers`: not run
- `settings.app-browser`: not run
- `settings.app-troupe-mcp`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 140 ms, candidate pass 5 ms; present "Chat Scenario Agent": reference pass 215 ms, candidate pass 9 ms
  - `b-preferences`: click [Settings] (reference ok; candidate ok via text); present "Preferences": reference pass 3 ms, candidate pass 2 ms; present "Interface zoom": reference pass 2 ms, candidate pass 1 ms
  - `c-page`: click [Troupe MCP] (reference ok; candidate ok via text); present "Let other AI apps use Troupe": reference pass 2 ms, candidate pass 2 ms
- `settings.app-shortcuts`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 140 ms, candidate pass 2 ms; present "Chat Scenario Agent": reference pass 214 ms, candidate pass 6 ms
  - `b-preferences`: click [Settings] (reference ok; candidate ok via text); present "Preferences": reference pass 20 ms, candidate pass 2 ms; present "Interface zoom": reference pass 6 ms, candidate pass 1 ms
  - `c-page`: click [Keyboard shortcuts] (reference ok; candidate ok via text); present "Reset all": reference pass 2 ms, candidate pass 2 ms
- `settings.app-about`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 149 ms, candidate pass 3 ms; present "Chat Scenario Agent": reference pass 171 ms, candidate pass 3 ms
  - `b-preferences`: click [Settings] (reference ok; candidate ok via text); present "Preferences": reference pass 2 ms, candidate pass 2 ms; present "Interface zoom": reference pass 2 ms, candidate pass 1 ms
  - `c-page`: click [About] (reference ok; candidate ok via text); present "This Troupe server, logs for bug reports, and a full reset.": reference pass 2 ms, candidate pass 2 ms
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
- `ssh.panel-menu`: the SSH section renders only in the desktop app, and the seeded world has no SSH host or saved profile
- `ssh.panel-context-menu`: the SSH section renders only in the desktop app, and the seeded world has no SSH host or saved profile
- `ssh.host-editor`: the SSH section renders only in the desktop app, and the seeded world has no SSH host or saved profile
- `ssh.host-menu`: the SSH section renders only in the desktop app, and the seeded world has no SSH host or saved profile
- `ssh.host-context-menu`: the SSH section renders only in the desktop app, and the seeded world has no SSH host or saved profile
- `ssh.delete-host`: the SSH section renders only in the desktop app, and the seeded world has no SSH host or saved profile
- `ssh.close-session`: needs a connected SSH session in the desktop app; the seeded world has no SSH host
- `ssh.file-editor`: needs a connected SSH session in the desktop app; the seeded world has no SSH host
- `ssh.new-entry`: needs a connected SSH session in the desktop app; the seeded world has no SSH host
- `ssh.delete-entry`: needs a connected SSH session in the desktop app; the seeded world has no SSH host
- `ssh.replace-files`: needs a connected SSH session in the desktop app; the seeded world has no SSH host
- `snapshots.page`:
  - `a-list`: present "Workspace Snapshots": reference pass 4 ms, candidate pass 2 ms; present "Before the route refactor": reference pass 1 ms, candidate pass 1 ms; present "Restore": reference pass 2 ms, candidate pass 1 ms
- `snapshots.create`:
  - `a-list`: present "Workspace Snapshots": reference pass 3 ms, candidate pass 1 ms; present "Before the route refactor": reference pass 1 ms, candidate pass 1 ms; present "Restore": reference pass 1 ms, candidate pass 1 ms
  - `b-modal`: click "Create New Snapshot" (reference ok; candidate ok via text); present "Create Snapshot": reference pass 2 ms, candidate pass 2 ms
- `snapshots.delete`:
  - `a-list`: present "Workspace Snapshots": reference pass 2 ms, candidate pass 4 ms; present "Before the route refactor": reference pass 1 ms, candidate pass 8 ms; present "Restore": reference pass 1 ms, candidate pass 6 ms
  - `b-modal`: click button[title="Delete"] (reference ok; candidate ok via recorded-point); present "Delete Snapshot": reference pass 2 ms, candidate pass 3 ms
- `snapshots.restore`:
  - `a-list`: present "Workspace Snapshots": reference pass 5 ms, candidate pass 2 ms; present "Before the route refactor": reference pass 1 ms, candidate pass 1 ms; present "Restore": reference pass 1 ms, candidate pass 1 ms
  - `b-modal`: click "Restore" (reference ok; candidate ok via text); present "Restore Snapshot": reference pass 2 ms, candidate pass 2 ms
- `automations.list`: not run
- `automations.detail`: not run
- `automations.delete`: not run
- `automations.secrets`: not run
- `automations.editor`: not run
- `automations.discard`: not run
- `automations.template-suggestions`: not run
- `automations.picker`: the picker is the tool field of an MCP tool step, enabled only when its MCP server lists tools; the seeded world has no MCP server
- `automations.add-node`: not run
- `github.panel`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 127 ms, candidate pass 14 ms; present "Chat Scenario Agent": reference pass 183 ms, candidate pass 6 ms
  - `b-panel`: click [GitHub] (reference ok; candidate ok via text); present "This project isn't a GitHub repository": reference pass 1 ms, candidate pass 155 ms; present "Retry": reference pass 1 ms, candidate pass 1 ms
- `github.item`: needs a project with a GitHub remote and a signed-in gh; the seeded repo has no remote and the host has no gh sign-in
- `github.choice-menu`: needs a project with a GitHub remote and a signed-in gh; the seeded repo has no remote and the host has no gh sign-in
- `github.handoff`: needs a project with a GitHub remote and a signed-in gh; the seeded repo has no remote and the host has no gh sign-in
- `github.item-menu`: needs a project with a GitHub remote and a signed-in gh; the seeded repo has no remote and the host has no gh sign-in
- `github.item-state-menu`: needs a project with a GitHub remote and a signed-in gh; the seeded repo has no remote and the host has no gh sign-in
- `github.merge-confirm`: needs a project with a GitHub remote and a signed-in gh; the seeded repo has no remote and the host has no gh sign-in
- `github.picker`: needs a project with a GitHub remote and a signed-in gh; the seeded repo has no remote and the host has no gh sign-in
- `shell.dashboard`:
  - `a-dashboard`: present "What should we do in alpha?": reference pass 139 ms, candidate pass 10 ms; present "Chat Scenario Agent": reference pass 192 ms, candidate pass 3 ms
- `shell.chat-route`: not run
- `shell.not-found`:
  - `a-not-found`: present "Page not found": reference pass 7 ms, candidate pass 1 ms; present "Return to Workspace": reference pass 1 ms, candidate pass 1 ms
- `shell.canvas`: not run
- `shell.canvas-unsaved`: opens only when a canvas fails to save as its project closes; the seeded host saves it
- `shell.browser`: browser tabs are native webviews in the desktop app; the web client cannot open one
- `shell.gate-web-token-gate-screen`: the matrix signs every client in with the seeded token, so the token gate never shows
- `shell.gate-server-setup-wizard`: shows only in the desktop app before a server is configured
- `shell.gate-restarting-screen`: shows only while the desktop app restarts its server
- `shell.gate-error-fallback`: shows only after the renderer throws, which no seeded step causes
- `shell.gate-onboarding`: shows only on a first run with no projects; the seeded world has four
