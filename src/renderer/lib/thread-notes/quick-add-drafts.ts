/** Unsent "Add a note" text per chat, kept for this window's lifetime. */
export const quickAddDrafts = new Map<string, string>()

/** The chat `from` goes on as `to`: a half-typed note goes along. */
export function moveQuickAddDraft(from: string, to: string): void {
  const draft = quickAddDrafts.get(from)
  if (!draft) return
  quickAddDrafts.delete(from)
  quickAddDrafts.set(to, draft)
}
