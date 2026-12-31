# Overlays

Pick one shell. Do not stack a second overlay library.

| Shell | File | When |
|---|---|---|
| `Dialog` | `ui/dialog.tsx` | Centered form or detail. `max-w-lg`, `bg-card rounded-2xl`. Overlay `bg-overlay/90`. |
| `Sheet` | `ui/sheet.tsx` | Slide-over. `side`: `top` \| `bottom` \| `left` \| `right` (default `right`). Overlay `bg-overlay/80`. Mobile bottom sheets use `side="bottom"`. |
| `ConfirmDialog` | `ConfirmDialog.tsx` | Desktop yes/no. Variants: `default` \| `danger` (not `destructive`). 400px, `bg-card`. Overlay `bg-overlay/60` with `backdrop-blur-sm`. |
| `AlertDialog` | `ui/alert-dialog.tsx` | Confirm already inside chat/mobile Radix trees (`ChatMessage`, `MobileFileExplorer`). `max-w-lg`. Overlay `bg-overlay/80`. The confirm is `AlertDialogAction` (primary chrome), Cancel is the outline secondary. |
| `SettingsWindow` | `settings/SettingsWindow.tsx` | The settings shell only: a full-window `fixed inset-0` surface with no scrim. It covers the native webviews, keeps the traffic lights, and traps Tab. Esc closes it unless a shortcut recorder is recording. Do not replace with `Dialog`. |
| `Popover` | `ui/popover.tsx` | Non-blocking extra UI (`RemoteAccessPopover`, the Rail worktree switcher). |
| `AnimatedMenuContent` | `ui/animated-menu-content.tsx` | A popover that opens and closes with the menu motion. `surface="panel"` for the V2 panel (model picker, mode menu): see [menus.md](menus.md). |

`Drawer` (`ui/drawer.tsx`, vaul) has no product call site. Do not add a second bottom-sheet stack — use `Sheet` `side="bottom"`.

New preference groups mount in `SettingsSection` inside `SettingsWindow` (`AppPreferences`, `ProjectSettings`). Do not open a standalone `Dialog` as a settings page.

Hand-rolled `fixed inset-0` scrims must use `bg-overlay/{40–90}`, never `bg-black`. Command palette / shortcut overlay uses `/40`. Default new centered modal: `Dialog`, not a custom motion card.

A hand-rolled `fixed inset-0` overlay registers with `useOverlayRegistration(id, open, ownerClose, { mobileShellOnly: true })` so system back closes it on the phone shell; pass the owner's own close (its in-flight and unsaved-changes guards), never a bypass.

```
Is it a confirm (yes/no, hard to undo)?
 ├── Desktop settings / sidebar / SSH → ConfirmDialog (danger if destructive)
 ├── Chat or mobile already on Radix → AlertDialog
 └── Else → ConfirmDialog
Is it a slide-over?
 └── Sheet
Is it the app settings window?
 └── SettingsWindow
Default → Dialog
```

## Rune

Rune draws every centred dialog in one shell (`crates/ui/src/overlay/dialog.rs`): `card` at radius 16, 24px of padding, a 16/24 title over 14/20 copy, the buttons at the end, and a 60% scrim with a 4px blur. `Dialog`, `Modal` and `ConfirmDialog` differ in what they hold, not in how they look. React keeps its three looks until it is removed.

- **Confirms use `ConfirmDialog`.** The title asks ("Delete “api”?"), the message says what follows, and the button names the action. No "Are you sure", no warning icon. Pass `loading_label("Deleting…")` with `loading`.
- **Anything that cannot be undone asks first**, from a menu row too. When the target can move while the question is open (a stash index), check it again before acting.
- **A form keeps what the user typed.** Pass `.keep_typed(ui::overlay::typed([...]))`: a press outside then does nothing, and Escape, the ✕ and Cancel still close it.
- **Cancel is `ButtonVariant::Outline`** in every dialog.
- **A finger on a phone's width gets the phone card** with 44px buttons, on its own. A third action stacks them, the confirm on top.
- **Every popover's surface is `ui::overlay::popover_surface`**: radius 12, a 0.5px `popover-edge`. Do not draw one by hand.
- The bottom sheet's handle is `field-border`, which keeps 3:1 on `popover` in every theme.
- **A copy that worked raises no toast.** A button that stays on screen shows its tick (`State::mark_copied`, `State::copy_words`); a menu row just closes. Two exceptions say it with a toast: a row that did something other than its label (Show in file manager copying the path), and an agent's own card button.

## Menus

Menus, pickers, panels and their rows: [menus.md](menus.md).

## Correct

```tsx
// AppPreferences.tsx
<ConfirmDialog
  isOpen={isResetDialogOpen}
  title="Reset Settings"
  message="Are you sure you want to reset all application settings to their default values? This cannot be undone."
  confirmLabel="Reset"
  cancelLabel="Cancel"
  variant="danger"
  onConfirm={handleResetConfirm}
  onCancel={() => setIsResetDialogOpen(false)}
/>
```

## Incorrect

```tsx
<div className="fixed inset-0 bg-black/60" />
<ConfirmDialog variant="destructive" />
<Drawer><DrawerContent>…</DrawerContent></Drawer>
```
