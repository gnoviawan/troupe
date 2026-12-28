import type { SidebarLayoutRecord, SidebarShow } from '@shared/types/sidebar-layout.types'
import { useEffect, useMemo, useRef } from 'react'
import { create } from 'zustand'
import { quickSessions } from '@/lib/acp-history-persistence'
import { chatNeedsYou } from '@/lib/agent-chat-attention'
import { markChatRead } from '@/lib/chat-read-sync'
import {
  DEFAULT_RAIL_VIEW,
  holdOrder,
  isDefaultRailView,
  matchRailShow,
  ownEntry,
  type RailChatState,
  type RailFilterHit,
  type RailView,
  railView,
  sortProjectIds
} from '@/lib/sidebar-layout'
import { type AcpSession, isEphemeralAcpSession, useAcpStore } from '@/stores/acp-store'
import { useChatActivityStore } from '@/stores/chat-activity-store'
import { sessionTurnBusy } from '@/stores/prompt-queue-orchestration'
import { useQuickChatStore } from '@/stores/quick-chat-store'
import { useShellLayoutStore } from '@/stores/shell-layout-store'
import { dispatchSidebarOp, useSidebarLayout } from '@/stores/sidebar-layout-store'
import type { Project } from '@/types/project'
import { buildChatCards } from '../chat-cards'
import { logRailEvent } from '../shell-log'
import { orderChatCards } from './rail-chat-arrange'

/**
 * The Rail's view options (sort and Show only), on the shared sidebar layout
 * so every device lists the same view, and the order hold that keeps rows
 * still under the pointer. Rune ports this as `rail_view_options.rs`.
 */

/** The view options, at their defaults until the shared layout is read. */
export function useRailView(): RailView {
  const layout = useSidebarLayout()
  return useMemo(() => railView(layout), [layout])
}

/** Set some view options, on every device. */
export function setRailView(changes: Partial<RailView>): void {
  const described = Object.entries(changes)
    .map(([field, value]) => `${field}=${value}`)
    .join(' ')
  logRailEvent(`view ${described}`)
  dispatchSidebarOp({ op: 'setView', ...changes })
}

/** Reset to defaults: Manual, Recent activity, All. */
export function resetRailView(): void {
  logRailEvent('view reset to defaults')
  dispatchSidebarOp({ op: 'setView', ...DEFAULT_RAIL_VIEW })
}

/** The view-options button's name, with what is on when it differs from the defaults. */
export function railViewLabel(view: RailView): string {
  if (isDefaultRailView(view)) return 'View options'
  return view.show === 'all' ? 'View options (sorted)' : 'View options (filtered)'
}

/** The empty state of each Show only, when no chat matches. */
export const SHOW_EMPTY: Record<Exclude<SidebarShow, 'all'>, string> = {
  'needs-you': 'No chats need you',
  running: 'Nothing running',
  unread: 'No unread chats'
}

/**
 * One chat's live state from the stores, as its row reads it
 * (`useAgentChatStatusSignals` then `liveStateOf`), for many chats at once.
 */
export function railChatState(
  sessionId: string,
  sessions: Record<string, AcpSession> | undefined,
  agentStatus: Record<string, string> | undefined,
  activity: ReturnType<typeof useChatActivityStore.getState>
): RailChatState {
  if (isEphemeralAcpSession(sessionId)) return 'idle'
  const session = sessions?.[sessionId]
  const record = activity.sessions[sessionId]
  const status = session ? agentStatus?.[session.agentId] : undefined
  if (chatNeedsYou(record, session, status)) return 'needs-you'
  if (record?.busy || (session?.status === 'active' && sessionTurnBusy(session))) return 'running'
  if (record?.unread && !activity.viewing.includes(sessionId)) return 'done'
  return 'idle'
}

/**
 * What Show only keeps, by project id: the chats it lists (the open chat
 * always among them). `null` while it shows all. A project with none is left
 * out.
 */
export function useRailShowHits(
  projects: readonly Project[],
  show: SidebarShow,
  openChatId: string | null
): Map<string, string[]> | null {
  const sessionIndex = useAcpStore((s) => s.sessionIndex)
  const sessions = useAcpStore((s) => s.sessions)
  const agentStatus = useAcpStore((s) => s.agentStatus) as Record<string, string> | undefined
  const activity = useChatActivityStore()
  const picks = useShellLayoutStore((s) => s.worktreePickByProject)
  const layout = useSidebarLayout()
  return useMemo(() => {
    if (show === 'all') return null
    const hits = new Map<string, string[]>()
    const agentNames = new Map<string, string>()
    for (const project of projects) {
      if (project.isArchived) continue
      const cards = orderChatCards(
        buildChatCards({ sessionIndex, project, pick: picks[project.id], agentNames }),
        layout,
        project.id
      ).filter((card) => !isArchivedChat(layout, card.entry.id))
      const chats = cards.map((card) => ({
        id: card.entry.id,
        state: railChatState(card.entry.id, sessions, agentStatus, activity)
      }))
      const open = cards.find(
        (card) => card.entry.id === openChatId || card.entry.chainIds?.includes(openChatId ?? '')
      )
      const kept = matchRailShow(show, chats, open?.entry.id ?? null) ?? []
      if (kept.length > 0) hits.set(project.id, kept)
    }
    return hits
  }, [projects, show, openChatId, sessionIndex, sessions, agentStatus, activity, picks, layout])
}

/**
 * What Show only keeps of the Quick chats, by id, with the open quick chat
 * always kept: `null` while it shows all, empty when none matches.
 */
export function useQuickChatShowHits(show: SidebarShow): Set<string> | null {
  const sessionIndex = useAcpStore((s) => s.sessionIndex)
  const sessions = useAcpStore((s) => s.sessions)
  const agentStatus = useAcpStore((s) => s.agentStatus) as Record<string, string> | undefined
  const activity = useChatActivityStore()
  const openId = useQuickChatStore((s) =>
    s.view.mode === 'chat' && s.view.readOnly !== true ? s.view.sessionId : null
  )
  return useMemo(() => {
    if (show === 'all') return null
    const chats = quickSessions(sessionIndex).map((chat) => ({
      id: chat.id,
      state: railChatState(chat.id, sessions, agentStatus, activity)
    }))
    return new Set(matchRailShow(show, chats, openId) ?? [])
  }, [show, sessionIndex, sessions, agentStatus, activity, openId])
}

function isArchivedChat(layout: SidebarLayoutRecord | null, id: string): boolean {
  return layout ? ownEntry(layout.chats, id)?.archivedAt !== undefined : false
}

/**
 * The text filter's hits and Show only's together (both must keep a chat).
 * A project the text filter keeps by its own name lists the chats Show only
 * keeps; folders show only around a kept chat.
 */
export function combineRailHits(
  text: Map<string, RailFilterHit> | null,
  show: Map<string, string[]> | null
): Map<string, RailFilterHit> | null {
  if (!show) return text
  const out = new Map<string, RailFilterHit>()
  for (const [projectId, ids] of show) {
    const hit = text ? text.get(projectId) : undefined
    if (text && !hit) continue
    const chatIds = !hit || hit.all ? ids : ids.filter((id) => hit.chatIds.includes(id))
    if (chatIds.length > 0) out.set(projectId, { all: false, chatIds, folderIds: [] })
  }
  return out
}

/** Each listed project's newest chat activity (epoch ms, 0 without chats). */
export function useProjectActivity(projects: readonly Project[]): Map<string, number> {
  const sessionIndex = useAcpStore((s) => s.sessionIndex)
  return useMemo(() => {
    const listed = new Set(projects.map((p) => p.id))
    const newest = new Map<string, number>()
    for (const entry of sessionIndex) {
      if (!entry.projectId || !listed.has(entry.projectId) || entry.discovered === true) continue
      newest.set(
        entry.projectId,
        Math.max(newest.get(entry.projectId) ?? 0, entry.lastActivityAt || 0)
      )
    }
    return newest
  }, [projects, sessionIndex])
}

/** `projects` in the project sort's order. */
export function sortProjects<T extends Project>(
  projects: readonly T[],
  sort: RailView['projectSort'],
  activity: ReadonlyMap<string, number>
): T[] {
  if (sort === 'manual') return [...projects]
  const byId = new Map(projects.map((p) => [p.id, p]))
  return sortProjectIds(
    projects.map((p) => ({ id: p.id, name: p.name, lastActivityAt: activity.get(p.id) ?? 0 })),
    sort
  ).flatMap((id) => {
    const project = byId.get(id)
    return project ? [project] : []
  })
}

/** Mark every chat the host calls unread as read, on every surface. */
export function markAllChatsRead(): number {
  const unread = Object.entries(useChatActivityStore.getState().sessions).filter(
    ([, record]) => record.unread && record.turnEnd
  )
  logRailEvent(`mark all read (${unread.length} chats)`)
  for (const [sessionId, record] of unread) markChatRead(sessionId, record.turnEnd!)
  return unread.length
}

/** Whether any chat is unread (Mark all as read has something to do). */
export function useAnyUnreadChat(): boolean {
  return useChatActivityStore((s) => Object.values(s.sessions).some((r) => r.unread))
}

/** How long the order stays held after the pointer leaves the Rail's lists. */
export const ORDER_HOLD_RELEASE_MS = 1000

interface OrderHoldState {
  pointerIn: boolean
  pressed: boolean
  /** The pointer left; the hold ends at the release timer. */
  lingering: boolean
  enter: () => void
  leave: () => void
  press: (down: boolean) => void
}

let releaseTimer: ReturnType<typeof setTimeout> | null = null

/** Marks an element the hold covers (spread with {@link railOrderHoldHandlers}). */
const HOLD_ATTR = 'data-rail-order-hold'

const overHeldList = (target: EventTarget | null): boolean =>
  typeof Element !== 'undefined' &&
  target instanceof Element &&
  target.closest(`[${HOLD_ATTR}]`) !== null

let watchingDocument = false

/**
 * React's `pointerleave` follows the React tree, not the DOM: moving into a
 * portal (the View options menu, a row's context menu) is no leave, and when
 * that portal unmounts under the pointer no leave ever comes. The hold would
 * then never let go, and Recent activity would stop re-sorting until the
 * pointer crossed the list again. So the document is watched too: the pointer
 * over anything outside a held list, out of the window, or the window losing
 * focus ends the hover, and a press ends wherever it is released.
 */
function watchDocument(): void {
  if (watchingDocument || typeof document === 'undefined') return
  watchingDocument = true
  const hold = () => useRailOrderHold.getState()
  document.addEventListener(
    'pointerover',
    (event) => {
      if (hold().pointerIn && !overHeldList(event.target)) hold().leave()
    },
    true
  )
  document.addEventListener(
    'pointerout',
    (event) => {
      // `relatedTarget` null: the pointer left the window.
      if (hold().pointerIn && event.relatedTarget === null) hold().leave()
    },
    true
  )
  const release = () => {
    if (hold().pressed) hold().press(false)
  }
  window.addEventListener('pointerup', release, true)
  window.addEventListener('pointercancel', release, true)
  window.addEventListener('blur', () => {
    release()
    if (hold().pointerIn) hold().leave()
  })
}

/**
 * The order hold: while the pointer is on the Rail's lists (and for a second
 * after it leaves), or a press is in progress, activity does not reorder
 * rows, so a row never jumps from under the cursor. A user's own change (a
 * view option, a move, a pin) writes the layout, which re-sorts at once.
 */
export const useRailOrderHold = create<OrderHoldState>((set) => ({
  pointerIn: false,
  pressed: false,
  lingering: false,
  enter: () => {
    watchDocument()
    if (releaseTimer) clearTimeout(releaseTimer)
    releaseTimer = null
    set({ pointerIn: true, lingering: false })
  },
  leave: () => {
    if (releaseTimer) clearTimeout(releaseTimer)
    set({ pointerIn: false, lingering: true })
    releaseTimer = setTimeout(() => {
      releaseTimer = null
      set({ lingering: false })
    }, ORDER_HOLD_RELEASE_MS)
  },
  press: (down) => {
    if (down) watchDocument()
    set({ pressed: down })
  }
}))

const isHeld = (s: OrderHoldState): boolean => s.pointerIn || s.pressed || s.lingering

/** Pointer handlers (and the marker the document watch reads) for a list the hold covers. */
export const railOrderHoldHandlers = {
  [HOLD_ATTR]: '',
  onPointerEnter: () => useRailOrderHold.getState().enter(),
  onPointerLeave: () => useRailOrderHold.getState().leave(),
  onPointerDown: () => useRailOrderHold.getState().press(true),
  onPointerUp: () => useRailOrderHold.getState().press(false),
  onPointerCancel: () => useRailOrderHold.getState().press(false)
}

/**
 * `ids` as last drawn while the order is held ({@link holdOrder}): rows still
 * listed keep their place and new ones go in where they belong. Any change of
 * `resets` (the layout, a sort) draws `ids` as given.
 */
export function useHeldOrder(ids: readonly string[], resets: readonly unknown[]): string[] {
  const held = useRailOrderHold(isHeld)
  const last = useRef<{ ids: string[]; resets: readonly unknown[] } | null>(null)
  const same =
    last.current !== null &&
    last.current.resets.length === resets.length &&
    last.current.resets.every((value, at) => Object.is(value, resets[at]))
  const order = held && same && last.current ? holdOrder(last.current.ids, ids) : [...ids]
  const key = order.join('\u0000')
  // Record what was drawn, after the render that drew it.
  useEffect(() => {
    last.current = { ids: key === '' ? [] : key.split('\u0000'), resets }
  })
  return order
}
