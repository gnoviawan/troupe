# Motion

Motion answers a question (what changed, where did it go, did my press land) or it does not ship. The more often a thing is seen, the less it moves. Tokens live in `src/renderer/index.css` (`--ease-*`, `--duration-*`, `--scale-*`); framer curves in `lib/motion.ts` and `chat/chat-motion.ts`.

## Should it move?

```
What happened?
 ├── Keyboard navigation, typing, scrolling, resize, drag → no animation
 │     (one exception: the docked composer that opens on focus, below)
 ├── The screen changes (Settings, a project, a quick chat, Snapshots, SSH, a tab) → no animation
 ├── The command palette opens or closes → no animation
 ├── Hover or focus → colour or fill only: transition-colors duration-150 ease-out
 ├── A press on a main button → the Button PRESS (below). Nothing else scales on press.
 ├── Something opens or closes (menu, popover, dialog, sheet) → the overlay timings below
 ├── A list or section collapses or expands → grid rows 0fr ↔ 1fr, never `height`
 ├── One element moves to a new place (the first-send composer) → a shared-element spring
 └── A value changes in a figure → no animation
```

Screens swap at once, as in a native app: a full-window fade draws two screens through each other. Keep motion for the small parts. Rune fades every element that mounts or leaves without an `El::transition` of its own, so a new full-window surface joins `apps/rune/crates/app/src/screen_swap.rs`; the commit that changes the screen then lands whole.

## Curves and durations

| Token | Value | Use |
|---|---|---|
| `--ease-out` | `cubic-bezier(0.23, 1, 0.32, 1)` | Anything the user caused: press, collapse, dialog |
| `--ease-smooth-out` | `cubic-bezier(0.22, 1, 0.36, 1)` | Menus and popovers |
| `--ease-drawer` | `cubic-bezier(0.32, 0.72, 0, 1)` | Sheets and the picker's Edit slide |
| `--ease-in-out` | `cubic-bezier(0.77, 0, 0.175, 1)` | Something already on screen moving |
| `--duration-quick` | 150ms | Hover, press, colour, closes |
| `--duration-fast` | 250ms | Menu and popover opens |

Never `ease-in` on UI (it delays the response), never `transition: all`, and never a bounce outside a celebration. Exits run faster than entrances: the user has already moved on.

## Patterns

| What | Open / in | Close / out | Where |
|---|---|---|---|
| Press (main buttons only) | `scale(0.97)`, 150ms, `--ease-out` | back to 1 | `PRESS` in `ui/button.tsx` |
| Menu, popover | 250ms, fade + `scale(0.97 → 1)`, `--ease-smooth-out` | 150ms, fade only | `index.css` popper rules, `MENU_MOTION_CLASS`, `AnimatedMenuContent` |
| Dialog, AlertDialog | 200ms, `--ease-out` | 140ms | `index.css` |
| Sheet | 300ms, `--ease-drawer` | 200ms | `index.css`, `ui/sheet.tsx` |
| Phone screen: a detail (chat, sub-agent, diff, file, settings) | slides in from the right, full width, while the one below moves 25% left under a 25% dim; 250ms, `--ease-drawer`. No fade, no scale | the exact reverse, 200ms | Android `nav/NavMotion.kt`; see "Phone screens" |
| Side panel | 200ms, `--ease-out` | 150ms | `panel-motion.ts`; Rune `ui::motion::panel` |
| Rail width | 200ms, `--ease-out`; at once from the keyboard | same | `rail-motion.ts`; Rune `ui::motion::panel_layout` |
| Collapse (Rail chat list) | 200ms rows + fade + 4px lift, `--ease-out` | 150ms | `RailChatCollapse` (`RailProjectChats.tsx`) |
| Collapse (framer) | 150ms `easeInOut`; chat 250ms smooth-out | same | `ui/collapse-expand-motion.tsx` |
| Chevron that turns | `rotate` 150ms, `--ease-out` | same | `project-item.tsx` |
| Subagent detail open (Wonder "M1") | the detail takes the chat column's place: the chat leaves 150ms (`opacity`, `x` 0 → −8) and the detail lands 60ms later, 250ms (`opacity`, `x` 12 → 0), `--ease-out`; the tray row's avatar flies to the header icon on `CHAT_SPRING_SOFT` (transform only); focus moves to Back | Back, Esc or Back to chat mirror it: the detail leaves 150ms (`opacity`, `x` 0 → 12), the chat returns 250ms from `x` −8 after 60ms, the header icon flies back into its row; the chat kept its scroll and draft, and focus returns to the row (the tray's header when the row is gone) | `chat/SubagentSurface.tsx`, `chat/SubagentAvatarGhost.tsx`, `chat/chat-motion.ts` (`detailExit`, `detailEnter`, `chatReturn`, `detailLeave`) |
| Subagent detail, next / previous | the body, the title and the agent line crossfade with `y` ±8 in the direction of travel, 250ms, `--ease-out`; the header frame and the footer stay put | same | `chat/SubagentDetail.tsx`, `chat/chat-motion.ts` (`siblingSwitch`) |
| First-send composer morph | spring `{ visualDuration: 0.35, bounce: 0 }`; the hero exits in 160ms; the transcript enters in 320ms after 80ms | — | `chat/chat-start-morph.tsx` |
| Composer opens on focus (docked desktop chat, React only: Rune's composer takes its second row from what is in it, at once) | focus opens one line into two rows: the body height and the editor glide together, 380ms, `--ease-drawer`; `+`, the context ring and send never move | the same glide back on a press outside an empty composer and after a send | `chat/composer/use-composer-fold.ts` |
| Mode chip and model pill labels (composer that opens on focus, React only) | at rest the mode chip is a square icon (32px with a 32×40 hit area; the warning pill 28px with 36×40), the full mode name in `aria-label` and the tooltip; the model pill shows the model name only. Opening: the mode name and the model's effort and chevron fade in after 60ms (once the placeholder has left the toolbar row), 150ms, `--ease-out` (`animate-label-in`); the warning pill's tint widens from the icon square on the same delay and curve with a clip-path (`animate-chip-tint-in`), so the hit area, the icon and the layout never move. The model pill is right-aligned, so it takes its new width at once and its content slides from where it was on the glide's 380ms `--ease-drawer`, clipped at its right edge so the new text enters from behind it (`use-compact-slide.ts`). Widths change in the same frame as the fold geometry, so the editor glides once and nothing jumps | labels go at once as the fold starts; the model name slides back on the same glide. Reduced motion: no fade, no slide | `chat/AgentHeader.tsx` (`ModeChip`), `agent-model-selector/AgentModelSelector.tsx`, `chat/composer/use-label-reveal.ts`, `use-compact-slide.ts` |
| Chat marks (Rune): the lines down the transcript's left edge, one per user message | under the pointer the nearest line grows and its neighbours with it, and the pill that names the message glides to it: 150ms, `--ease-out`, picking up from where they are as the pointer slides (offsets only, no layout). The pill enters on the tooltip timings, once | the lines shrink on the same 150ms; the pill leaves as a tooltip. Reduced motion: at once, and the pill only fades | Rune `ui::chat::marks` |
| Composer grows a line | body height, 150ms, `--ease-out`, up to six lines (136.5px), then the editor scrolls; a new line mid-grow picks up from where the card is | the same on a deleted line | `chat/composer/use-composer-fold.ts` |
| Status rail entrance | 150ms, fade + `scale(0.97 → 1)`, origin top right, `--ease-smooth-out` | 120ms, fade only | `chat/ChatStatusChips.tsx` |
| Status rail segment add, remove | 150ms fade in | 120ms fade out, out of layout at once. The rail height does not animate | `chat/ChatStatusChips.tsx` |
| Status mark crossfade (spinner, red dot, none) | 150ms, fade + `scale(0.9 → 1)`, `--ease-out` | same | `chat/StatusChip.tsx` |
| Blue dot pop | 250ms, `scale(0.6 → 1)`, `--ease-bounce`, once on mount | none | `chat/StatusChip.tsx` |

A press is `scale(0.97)`: never below 0.95, never on a full-width row, a menu item, a chip, a tab or an icon button. A row that shrinks reads as the layout jumping. The status rail segments follow this rule: a press changes the fill only, with no scale.

The blue dot pop is the one bounce outside a celebration. It plays once, when the dot mounts, and never loops. The rail uses opacity and `scale` only, and its reduced path is opacity only.

Tailwind v4's `scale-*` and `rotate-*` set the CSS `scale` and `rotate` properties, not `transform`. `transition-transform` covers them; a hand-written list must name them, or the change snaps: `transition-[scale,background-color]`, never `transition-[transform,…]` for an `active:scale-*`.

### Phone screens

On a phone one screen covers the next, so the move says where it went. One function picks the move from the two back stacks (`navMove` in `apps/android/app/.../nav/NavMotion.kt`); screens do not choose their own. A screen never fades or scales.

- A tab switch is instant. So are search, boot and sign-in, and a screen that swaps its subject in place (Previous and Next on a diff) and a sent message's page turning into its chat once the host has it.
- A back swipe plays the same slide under the finger, 1:1 from either edge, and finishes from where it is let go.
- Back during a push turns round from where the page is. The screen that is leaving or covered takes no taps, so a double tap never navigates twice.
- Right to left mirrors the side. A swipe goes the way the finger goes.
- A long chat that loads while its page slides in waits for the page to land before it draws.
- A sheet's pushed view uses the sheet timing: 300ms in, 200ms back.
- The jump pill, the dock rows above the composer and the message menu follow the rows above (status rail, collapse, menu).

### The composer exception

The docked desktop composer (flag `termul.composerOpensOnFocus`, on by default; `localStorage.setItem('termul.composerOpensOnFocus', '0')` turns it off) is the one place where typing moves something: its card grows a line at a time. It also animates a height, which the tree above rules out for sections. Both are deliberate:

- The size change answers a question (the composer opened, a line was added), and the controls stay put, so nothing the user aims at moves.
- The editor (Tiptap) changes its own height outside a React render, so a Motion `layout` snapshot always comes after the change. `useComposerFold` sets the body height and the editor's place itself and plays a WAAPI FLIP from what is on screen. A change mid-glide picks up from there; nothing restarts or stacks.
- The toolbar is laid out from the body's bottom and the editor is anchored to the bottom, so the glide is a height change and a translate, never a scale: text never stretches.
- The start screen composer stays open. On the first send the composer takes its one-line layout as the morph starts, so the morph's spring carries it from the start-screen card straight to the one-line bar: one motion, no fold after it lands. The placeholder would be clipped at the editor's top edge while it travels, so it is hidden for the morph (120ms fade out) and fades back in (150ms, `--ease-out`) as soon as the composer lands on screen: the first frame where the frame and its row are within 2px of their final rects, position and size (`use-morph-landed.ts`), or Motion's completion if that comes first. Completion alone waits out the spring's sub-pixel tail, a few hundred ms later; reduced motion shows it at once. Normal open and fold never fade it. During the morph each toolbar control (the `+` group, the model pill, Send) moves on its own `layout="position"`, not the right-aligned group as one box: Motion measures a box from its left edge, so a group that narrows would jump. The model pill's own slide is off for the morph (the spring carries it), and the body does not clip, so Send is never cut at the card's edge. A pane narrower than 400px and the phone keep the always-open composer.
- Reduced motion: the composer opens, folds and grows at once.

Do not copy this for other surfaces; a collapsible section still uses grid rows.

## Reduced motion

Every motion has a reduced path, written next to it:

- CSS: `motion-reduce:transition-none`, `motion-reduce:animate-none!`, `motion-reduce:active:scale-100`.
- Framer: `useReducedMotion()`, then `{ duration: 0 }` (`INSTANT`) or a fade.
- Phone screens swap at once, and a back swipe keeps the page still until it is let go.
- Menus and popovers fall back to a 150ms fade (`index.css`). The composer morph switches at once, and so does the composer that opens on focus.

## Correct

```tsx
// ui/button.tsx — one press for every main button
const PRESS =
  'active:scale-[0.97] motion-reduce:active:scale-100 transition-[scale,background-color,box-shadow] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)]'
```

## Incorrect

```tsx
// A row that shrinks, a curve that waits, and a transition that never animates scale
<button className="w-full active:scale-[0.96] transition-[transform] ease-in">Opus 5.5</button>
```
