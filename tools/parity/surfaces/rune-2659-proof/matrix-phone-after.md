# Parity matrix: rune-web against react (/root/rune-research/wt-effort-flyout/dist-web), phone profile

Surfaces: 39 (ported 0, needs-review 1, partial 0, broken 0, blocked 5, unverified 33, pending-unit 0).
Zero difference on every step: exact 0 of 39, perceptual 0 of 39.

| Score | All surfaces | Measured surfaces only |
| --- | ---: | ---: |
| Unweighted | 0.0% | 0.0% |
| Usage-weighted | 0.0% | 0.0% |

## By area

| Area | Weight | Surfaces | Ported | Needs review | Partial | Broken | Not measured | Area score |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| chat | 17 | 7 | 0 | 1 | 0 | 0 | 6 | 0.0% |
| composer | 14 | 3 | 0 | 0 | 0 | 0 | 3 | 0.0% |
| terminal | 14 | 3 | 0 | 0 | 0 | 0 | 3 | 0.0% |
| rail | 9 | 8 | 0 | 0 | 0 | 0 | 8 | 0.0% |
| git | 9 | 4 | 0 | 0 | 0 | 0 | 4 | 0.0% |
| explorer | 7 | 4 | 0 | 0 | 0 | 0 | 4 | 0.0% |
| settings | 4 | 2 | 0 | 0 | 0 | 0 | 2 | 0.0% |
| palette | 3 | 2 | 0 | 0 | 0 | 0 | 2 | 0.0% |
| automations | 1 | 1 | 0 | 0 | 0 | 0 | 1 | 0.0% |
| github | 1 | 3 | 0 | 0 | 0 | 0 | 3 | 0.0% |
| notifications | 1 | 1 | 0 | 0 | 0 | 0 | 1 | 0.0% |
| snapshots | 0.5 | 1 | 0 | 0 | 0 | 0 | 1 | 0.0% |

## Surfaces

Status is `ported` only when no step differs perceptually, or when a review in `tools/parity/reviews.ts` covers the difference (marked reviewed). Any other difference reads `needs-review`. Reference and candidate count passed actions plus checks over the total. Mismatch is exact / perceptual for the last step, over the full frame (1280x800 on desktop, 390x844 on the phone) and over the region the surface names. Text, icons and boxes are the perceptual mismatch within the pixels of each part, over the region when there is one. Max exact and max perceptual are the most mismatched pixels in the full frame of any step.

| Surface | Area | Status | Reference | Candidate | Full | Region | Text | Icons | Boxes | Max exact px | Max perceptual px |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `chat.header-selector-modal` Chat header selector (phone modal) | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `automations.add-node-sheet` Add a step sheet (phone) | automations | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `github.choice-sheet` GitHub choice sheet | github | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `github.item-sheet` GitHub item actions sheet | github | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `github.picker-sheet` GitHub picker sheet | github | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `phone.drawer` Shell drawer | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.header-more` Header more sheet | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.project-sheet` Project switcher sheet | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.composer-add` Composer add sheet | composer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.message-actions` Message actions sheet | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.recents-actions` Recents row actions sheet | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.terminal-actions` Terminal actions sheet | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.drawer-editors` Drawer Editors section | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.git-sheet` Git changes sheet | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.commit-more` Commit composer more-actions menu | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.files` Project files sheet | explorer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.file-actions` File actions sheet | explorer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.file-delete` Delete file confirm | explorer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-a11y-floor` Live region behind an open drawer | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-chat-dock-approvals` Chat dock above the transcript | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-composer-row` Composer row and the model sheet | composer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-drawer-home` Drawer home: sections, search, Recents | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-message-actions` Message action row on a settled turn | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-mobile-approval-edge-states` Approval and elicitation edge states | chat | blocked | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-mobile-back-stack-tail` Snapshot modals on the phone | snapshots | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-mobile-drawer-and-files-gaps` Files from the More sheet | explorer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-mobile-git-history-layout` Git history rows on the phone | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-mobile-header-palette-parity` Command palette from the header | palette | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-mobile-integration-reconcile` Git sheet focus return | git | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-mobile-terminal-screen-reader-mode` Terminal screen reader mode switch | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-mobile-text-field-zoom` Focused composer on the phone | composer | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-mobile-toast-dock-clearance` Toast above the composer dock | notifications | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-native-text-selection` Chat prose on the phone | chat | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-overlay-back-stack` Drawer to project settings in one tap | settings | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-shell-fixes` Palette New Project opens its modal | palette | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-shell-header` Header subtitle opens the project sheet | rail | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-terminal-key-bar` Terminal key bar | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.journey-text-field-zoom` Command history search on the phone | terminal | unverified | n/a | n/a |  |  |  |  |  |  |  |
| `phone.effort-sheet` Phone launcher Effort from the model sheet | chat | needs-review | 9/9 | 9/9 | 88.7% / 21.94% |  | 34.52% | 27.70% | 20.39% | 291938 | 72220 |

## Differences

- `phone.effort-sheet` `a-dashboard`: 4565 px in the 358x797 region at 16,17 (text 12.33%, icons 18.56%, boxes 0.12%)
- `phone.effort-sheet` `b-sheet`: 7713 px in the 378x788 region at 6,32 (text 7.33%, icons 14.24%, boxes 0.89%)
- `phone.effort-sheet` `c-effort`: 72220 px in the 378x800 region at 6,32 (text 34.52%, icons 27.70%, boxes 20.39%)

## Flakes

No surface needed a rerun.

## Driven interactions and literal results

- `chat.header-selector-modal`: needs an agent that offers models and config options; the scripted agent offers none
- `automations.add-node-sheet`: not run
- `github.choice-sheet`: needs a project with a GitHub remote and a signed-in gh; the seeded repo has no remote and the host has no gh sign-in
- `github.item-sheet`: needs a project with a GitHub remote and a signed-in gh; the seeded repo has no remote and the host has no gh sign-in
- `github.picker-sheet`: needs a project with a GitHub remote and a signed-in gh; the seeded repo has no remote and the host has no gh sign-in
- `phone.drawer`: not run
- `phone.header-more`: not run
- `phone.project-sheet`: not run
- `phone.composer-add`: not run
- `phone.message-actions`: not run
- `phone.recents-actions`: not run
- `phone.terminal-actions`: not run
- `phone.drawer-editors`: not run
- `phone.git-sheet`: not run
- `phone.commit-more`: not run
- `phone.files`: not run
- `phone.file-actions`: not run
- `phone.file-delete`: not run
- `phone.journey-a11y-floor`: not run
- `phone.journey-chat-dock-approvals`: not run
- `phone.journey-composer-row`: not run
- `phone.journey-drawer-home`: not run
- `phone.journey-message-actions`: not run
- `phone.journey-mobile-approval-edge-states`: needs an agent elicitation or approval; the scripted agent asks for neither
- `phone.journey-mobile-back-stack-tail`: not run
- `phone.journey-mobile-drawer-and-files-gaps`: not run
- `phone.journey-mobile-git-history-layout`: not run
- `phone.journey-mobile-header-palette-parity`: not run
- `phone.journey-mobile-integration-reconcile`: not run
- `phone.journey-mobile-terminal-screen-reader-mode`: not run
- `phone.journey-mobile-text-field-zoom`: not run
- `phone.journey-mobile-toast-dock-clearance`: not run
- `phone.journey-native-text-selection`: not run
- `phone.journey-overlay-back-stack`: not run
- `phone.journey-shell-fixes`: not run
- `phone.journey-shell-header`: not run
- `phone.journey-terminal-key-bar`: not run
- `phone.journey-text-field-zoom`: not run
- `phone.effort-sheet`:
  - `a-dashboard`: wait 4000 ms (reference ok; candidate ok via none); present "What should we do in alpha?": reference pass 25 ms, candidate pass 28 ms
  - `b-sheet`: click #agent-model-selector-trigger (reference ok; candidate ok via recorded-point); wait 1500 ms (reference ok; candidate ok via none); present "Effort": reference pass 6 ms, candidate pass 7 ms
  - `c-effort`: click [data-sheet-subview-trigger="option:thinking"] (reference ok; candidate ok via recorded-point); wait 1000 ms (reference ok; candidate ok via none); present "Low": reference pass 7 ms, candidate pass 3 ms; present "Medium": reference pass 5 ms, candidate pass 12 ms
