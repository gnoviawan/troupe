/**
 * Clip overflow without making a scroll container (#2324).
 *
 * `overflow: hidden` clips but is still a scroll container: `focus()`,
 * `scrollIntoView()` and a caret reveal can leave a `scrollTop` on it that
 * nothing resets. `overflow: clip` forbids all scrolling. An engine without
 * it (WebKit before Safari 16) falls back to `hidden`, so content stays
 * clipped there.
 *
 * A clip box is not a scroll container, so its flex minimum size is its
 * content: add `min-h-0` / `min-w-0` on the main axis of a flex item that
 * must shrink.
 */
export const OVERFLOW_CLIP = 'overflow-clip not-supports-[overflow:clip]:overflow-hidden'
