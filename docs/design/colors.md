# Colors

Tokens are OKLCH `"L C H"` on `:root`. Tailwind maps `oklch(var(--token) / <alpha-value>)`. `applyColorTheme` overwrites `:root` at startup. Fallbacks live in `src/renderer/index.css`.

## Allowed layers

1. Semantic roles: `background`, `foreground`, `card`, `popover`, `primary`, `primary-fill`, `secondary`, `muted`, `accent`, `destructive`, `destructive-fill`, `success`, `success-fill`, `done`, `done-fill`, `warning`, `connection`, `border`, `input`, `field-border`, `ring`, `focus-ring`, `overlay`.
2. Product identity: `project-{blue,purple,green,yellow,red,cyan,pink,orange,gray}` — chips, graph lanes, pickers only.
3. Legacy: `status-bar` and `status-bar-{color}`. `applyColorTheme` still writes them, but no UI paints them since the status bar left (Sidebar V2). Never use them.
4. Diff: `diff-added` (with `diff-added-foreground` and `diff-added-border` for line chrome), `diff-modified` (a changed file, not a warning). Deletions use `destructive`.
5. Terminal grid: `terminal-bg` / `terminal-fg`. `terminal-bg` equals `background`. xterm `theme.background` must use the same hex. Do not leave the xterm viewport at `#000`.

Nothing else exists. `green-500`, `amber-400`, `white`, `black` are bugs.

The default dark theme (`termul`) paints neutrals from an explicit ramp. Other themes still derive surfaces from one neutral plus a 4% brand tint. Troupe uses the Interfere blue (`termul-brand.ts`): link and text `--primary` is `#3b9eff`; the solid fill `--primary-fill` (also `--accent` and `--sidebar-primary`) is pinned to `#0d74ce` through `chrome.brandFill`, with white `--primary-foreground` (4.77:1). Hover `#0e6abe` (5.49:1) and pressed `#0e60ae` (6.36:1) are shared with Troupe Light.

| Token | Role | Source |
| --- | --- | --- |
| `background`, `terminal-bg`, `surface-darker` | Page canvas | Void `#08090a` |
| `card`, `surface-dark` | Raised panel | Carbon `#0f1011` |
| `popover`, `secondary`, `sidebar-background` | Menu, hover, sidebar | Obsidian `#161718` |
| `muted` | Recessed well | Midpoint of Obsidian and the border, same hue |
| `border`, `input` | Hairline | Graphite lightness on the Void hue (`#23252a` drifts off that hue) |
| `field-border` | Edge of text fields and select triggers | `border` lifted until it reaches 3:1 on card, background and popover (WCAG 1.4.11) |
| `foreground` | Primary copy | Bone `#e5e5e6` |
| `secondary-foreground` | Secondary labels | Mist `#d0d6e0` |
| `muted-foreground` | Muted copy | Fog `#8a8f98` |
| `ring` | Theme ink (keycap highlight, not focus) | Bone |
| `focus-ring` | Keyboard focus edge | A tint of `ring` lifted until it reaches 4:1 on card, background and popover |

The default light theme (`termul-light`) uses pure neutral grays (chroma 0, no blue cast). The main panel, cards and popovers are white `#ffffff`, and the rail sits one step down on `#f5f5f5`, split by a 0.5px hairline. Raised items stay white and take their edge from a tactile shadow ring drawn in the ink `#171717` (`--keycap-shadow`, `--shadow-control`, `--elevation-*`), not from a fill change. Brand is the same blue family as Troupe dark: fill `#0d74ce` with white text, hover `#0e6abe`, pressed `#0e60ae`. `--primary` text resolves to `#026ec6`: the AA solver darkens `#0d74ce` so it also clears 4.5:1 on the `secondary` wash (`#0d74ce` on `#f0f0f0` is about 4.3:1). `--accent` is the brand fill, not maroon. Status hues stay. Other families keep derived surfaces.

| Token | Role | Source |
| --- | --- | --- |
| `background`, `terminal-bg` | Main panel and terminal | White `#ffffff` |
| `card`, `popover` | Raised panels | Container `#ffffff` |
| `--rail-ground` (component token) | Rail and tool strip | `#f5f5f5` |
| `sidebar-background` | Settings and other sidebars | `#f5f5f5` |
| `secondary` | Hover wash | `#f0f0f0` |
| `muted` | Quiet well, composer tray | `#f3f3f3` |
| `border` / `input` | 0.5px hairline / input edge | `#e3e3e3` / `#e0e0e0` |
| `foreground` | Primary copy | `#171717` (17.9:1 on white) |
| `secondary-foreground` | Row labels, tab titles | `#4d4d4d` (7.8:1 on the rail) |
| `muted-foreground` | Meta, timestamps, icons | `#6b6b6b` (4.9:1 on the rail) |

`--primary`, `--success`, `--warning`, and `--destructive` are text-on-card tokens (AA-shifted). Solid primary / success / destructive buttons use `bg-primary-fill` / `bg-success-fill` / `bg-destructive-fill` with matching `*-foreground`. Solid warning buttons use `bg-warning text-warning-foreground`. Do not use `--accent` for new state. In Troupe themes it is the solid brand fill. Selection, hover and focus are neutral (see State). Washes stay on the text token (`bg-primary/10 text-primary`).

## Component tokens

Full CSS values (not `"L C H"`), set per theme through `ThemeChrome.tokens`. Every theme without chrome tokens gets `COMPONENT_TOKEN_DEFAULTS` in `lib/themes/component-tokens.ts` (`theme-regression.test.ts` pins them). Troupe Light overrides them in `termul-light-chrome.ts`.

| Tokens | Consumer |
| --- | --- |
| `--primary-fill-hover`, `--primary-fill-active` | `bg-primary-fill-hover`, `bg-primary-fill-active` on `default` / `composer` buttons |
| `--shadow-emboss`, `--shadow-emboss-hover` | `shadow-emboss`, `shadow-emboss-hover` |
| `--switch-track-{on,off}{,-hover,-active,-disabled}`, `--switch-thumb-{on,off}{,-disabled}`, `--switch-thumb-shadow`, `--switch-disabled-opacity` | `.switch-track`, `.switch-thumb` (index.css). Do not put `ring-*` or `shadow-*` utilities on the thumb; they override the token. |
| `--elevation-{2xs,xs,sm,md,lg,xl,2xl}`, `--elevation-{pill,panel,menu}` | `shadow-*` utilities (tailwind.config.ts) |
| `--skeleton` | `Skeleton` fill (alpha in Troupe Light, so it reads on page and card) |
| `--ghost-hover-foreground` | `ghost` hover ink. Defaults to `accent-foreground`; Troupe uses `foreground`. |
| `--control-fill`, `--control-fill-hover`, `--shadow-control` | The raised secondary control: `secondary` / `outline` buttons (`bg-control-fill shadow-control hover:bg-control-fill-hover`). Dark: a 0.5px `popover-edge` outline and a black 1px drop. Light: a 1px ink ring at 8% and a 1px drop at 12%. |
| `--popover-edge` | The 0.5px edge of popovers and panels: `popover` mixed with 19.5% `foreground` (`outline-popover-edge`). |
| `--rail-hover-panel-shadow` | `shadow-rail-hover-panel`: the drop of the V2 panel surface (model picker, mode menu, rail hover panels). |
| `--rail-ground` | The Rail and tool strip ground (`bg-rail-ground`). Defaults to the page; Troupe Light sets it one step below the white panel. Cutouts on the Rail use it too, and `--rail-row-hover-solid` is the row wash flattened on it. |
| `--keycap-fill`, `--keycap-shadow`, `--rail-keycap-fill`, `--rail-keycap-shadow` | The `.keycap` surface, and its Rail variant inside `[data-rail-surface]`. |

Terminal ANSI colors and selection do not follow `--primary`. Troupe pins them in `termul-terminal.ts` (`palette.terminal`), so a brand change never alters terminal output.

## Computer Use indicator

`comu-overlay.html` (the screen-edge indicator) draws over any wallpaper or app and loads no app theme, so `src/renderer/comu-overlay/overlay.css` fixes its own tokens to Troupe dark values: `--comu-overlay-glow` is dark `--primary` (live work), and `--comu-overlay-surface`, `--comu-overlay-text`, `--comu-overlay-border` are dark `--card`, `--card-foreground`, `--border`. Change them together with the dark theme.

## State

| State | On `background` / `card` | On `popover` (menus, pickers, panels) |
| --- | --- | --- |
| Hover | `bg-foreground/[0.03]` | `bg-foreground/[0.06]` |
| Rail row text, Rune | At rest a row's name is halfway between `secondary-foreground` and `muted-foreground` (`ui::shell::row_ink`), and the navigation rows are `muted-foreground`. Only the open chat, its project, the open SSH host and the row under the pointer stand out: pure white `#ffffff` in dark themes, `foreground` in light ones | n/a |
| Rail row hover (hover and focus-within) | `bg-row-hover` (3%); a fade that ends in it uses `from-row-hover-solid`. Icon-only rows on the collapsed Rail use `bg-foreground/[0.06]`. | n/a |
| Picked / you are here | `.keycap` (index.css) | `bg-foreground/10`, no tick (`PICKER_ROW_SELECTED`, `MENU_PICKED_CLASS`) |
| A chosen card in a list | `bg-foreground/[0.03] ring-1 ring-foreground/[0.12]` | n/a |
| Active segment in a track | `.keycap` | `bg-foreground/10` |
| Focus | `focus-ring` (dim, 4:1) | `focus-ring` (dim, 4:1) |

Picked (10%) is always stronger than hover (6%), so the two never look alike. A tick belongs only to a checkbox item, where several rows can be on at once (`DropdownMenuCheckboxItem`, `ContextMenuCheckboxItem`, `Select`). A pick-one row never shows a tick: the fill says it.

The Rail and the tool strip paint `bg-rail-ground` (`--rail-ground`): the page in most themes, one step below the white panel in Troupe Light. The Rune client differs in dark themes: its Rail and tool strip sit halfway between the page and `sidebar-background` (`#0f1011` on `#08090a` in Troupe dark; `RUNE_DARK_VARS` in `scripts/rune/gen-themes.ts`). Its open chat row and open workspace tab share `--rail-keycap-fill`, there `muted` mixed 6% toward `foreground` (`#272829` in Troupe dark), with the open tab's text in `ui::shell::row_ink`. The main area and the right panel paint `bg-background` (Sidebar V2, Paper 2.2); 0.5px `border` hairlines split the columns. Keycaps inside it (`[data-rail-surface]`) fill with `--rail-keycap`: `muted` in dark themes, `muted` plus 6% `foreground` in light themes. `--row-hover-solid` is flattened over `--background`, and `--rail-row-hover-solid` over the Rail ground. Rail hover panels re-point both at the popover fill (`RAIL_HOVER_PANEL_GROUND_CLASS`), so cutouts match the panel. The open project row is plain; only the open chat row under it takes the keycap.

Blue (`primary`, `primary-fill`) has three jobs only: live work (a running agent, a working spinner, a drop target), the one primary button in a view, and count badges that ask for attention (`CountBadge` in `components/ui/count-badge.tsx`: the Git change count on the tool strip Changes button and the Git Changes tab, `bg-primary-fill text-primary-foreground`). Focus, selection and hover stay neutral.

## Background

```
Is it the page or the Terminal grid?
 ├── Yes → bg-background or bg-terminal-bg (same colour)
 └── No
      ├── Raised panel / modal card → bg-card
      ├── Menu / select list → bg-popover
      ├── Raised control (secondary button) → bg-control-fill + shadow-control
      ├── Recessed well → bg-muted
      ├── Hover wash → bg-foreground/[0.03] or /[0.06] (see State). Never bg-secondary on a menu row: it equals popover in Troupe Dark.
      └── Scrim behind a modal → bg-overlay/{40–90} (see overlays.md)
```

## Text

```
On background / card / popover?
 ├── Primary copy → text-foreground
 ├── Secondary copy / labels → text-muted-foreground
 ├── Disabled copy (custom chrome) → text-disabled-foreground
 └── On a solid primary / destructive / success fill → matching *-foreground
```

## Syntax

Code color is not a UI token. The editor, chat fences, and diffs share one map: `resolveSyntaxColors`. Troupe's map is `termul-syntax.ts`. Other families keep their own overrides.

Troupe follows Vercel's Geist code style. Pink is a keyword. Green is a string. Purple is a function or type name. Indigo is a name being declared. Sky is a number, boolean, or null. Amber is a property or JSX attribute. Teal is a JSX tag. A name being read stays on the foreground, so color only marks meaning. Comments stay neutral gray. Each role keeps the same hue in light and dark: light uses Geist's 900 step, dark lifts it to about L 70.

Roles that sit next to each other stay at least 15° apart in OKLCH hue. Do not use the olive, brown, and khaki set from VS Code Dark+ (`#6a9955`, `#ce9178`, `#dcdcaa`). Do not use the UI blue (`primary`) as a syntax hue. Each syntax color must clear WCAG AA (4.5:1) on the theme background and on the card.

## Incorrect

```tsx
// Incorrect — palette primitive
<p className="text-red-400">Failed to load</p>
<div className="bg-black/50" />
```

```tsx
// Correct — from FileExplorer.tsx
<p className="text-sm text-destructive">Failed to load project files.</p>
<div className="fixed inset-0 z-50 flex items-center justify-center bg-overlay/50" />
```

## Glass (Rune)

Glass is an experiment (Settings → Experimental) over any dark theme, in the Rune client only (#4118). Light themes, the phone layout and a system that asks for less transparency stay solid. `colors.background` never turns translucent. A surface asks `ui::glass` (`apps/rune/crates/ui/src/glass.rs`) instead:

| Surface | Call |
|---|---|
| Fill of a pane inside the workspace card | `glass::pane(solid)` |
| Menu, dialog, toast or composer that floats | `.float_fill(t, solid)` |
| Code block or table set into a pane | `glass::well(t, solid)` |
| Hairline on glass | `glass::line(t, solid)` |

Each returns `solid` while glass is off. On glass the view draws with `glass::tokens(t)`, where neutral controls and edges are translucent ink instead of solid greys; `border`, `muted`, `secondary` and `card` stay solid. Do not fade content out under a painted gradient of the ground colour: on glass it shows as a band. Use `scroll_edge_fade`.
