/**
 * The computer menu under a composer. A pick opens New chat on that computer,
 * and the message being written goes along.
 *
 * A browser switches computers with a page reload, so the message travels in
 * `sessionStorage`. The composer it was written in keeps its saved draft until
 * the message has landed, so a computer that does not answer loses nothing.
 */

import { PersistenceKeys } from '@shared/types/persistence.types'
import { useEffect, useRef } from 'react'
import { toast } from 'sonner'
import { persistenceApi } from '@/lib/api'
import { CANVAS_TOKEN_START } from '@/lib/composer/canvas-tokens'
import { NOTE_TOKEN_START } from '@/lib/composer/note-tokens'
import { getActiveHostId, switchHost } from '@/lib/host-context'
import { announceRecoveredLaunchDraft, mergeRecoveredPrompt } from '@/lib/launch-draft-recovery'
import { logFrontendError } from '@/lib/log-api'
import { CONV_TOKEN_START, FILE_TOKEN_START } from '@/lib/skill-tokens'
import { isTauriContext } from '@/lib/tauri-runtime'
import { useProjectStore } from '@/stores/project-store'
import { useQuickChatStore } from '@/stores/quick-chat-store'
import { useWorkspaceStore } from '@/stores/workspace-store'
import { resolveLaunchProject, waitForVisibleProject } from './launch-handoff'

const MOVE_KEY = 'troupe.composerMove'
const LEFT_KEY = 'troupe.composerMoved'
/** The project id that the quick launcher's draft is saved under. */
const UNASSIGNED = '__unassigned__'

/** A message on its way to another computer. */
interface ComposerMove {
  to: string
  /** The computer the message was written on. */
  from: string
  fromName: string
  /** Where the message is saved on that computer. */
  draftKey: string | null
  projectName: string | null
  text: string
  /** The message points at something that only its own computer has. */
  stays: boolean
}

/** A saved draft whose message has landed on another computer: it is deleted when it is next read. */
interface MovedDraft {
  host: string
  draftKey: string
  text: string
}

interface LiveDraft {
  text: string
  hasAttachments: boolean
}

const liveDrafts = new Map<string, () => LiveDraft>()

/** Lets the computer menu read what a composer on screen holds, by its draft key. */
export function useLiveComposerDraft(
  draftKey: string | null,
  text: string,
  hasAttachments: boolean
): void {
  const latest = useRef<LiveDraft>({ text, hasAttachments })
  latest.current = { text, hasAttachments }
  useEffect(() => {
    if (!draftKey) return
    const read = (): LiveDraft => latest.current
    liveDrafts.set(draftKey, read)
    return () => {
      if (liveDrafts.get(draftKey) === read) liveDrafts.delete(draftKey)
    }
  }, [draftKey])
}

function readSession<T>(key: string): T | null {
  try {
    const raw = globalThis.sessionStorage?.getItem(key)
    return raw ? (JSON.parse(raw) as T) : null
  } catch {
    return null
  }
}

function saveSession(key: string, value: unknown): void {
  try {
    if (value === null) globalThis.sessionStorage.removeItem(key)
    else globalThis.sessionStorage.setItem(key, JSON.stringify(value))
  } catch {
    // Without session storage the computer opens and the message stays where it was written.
  }
}

const readMove = (): ComposerMove | null => readSession(MOVE_KEY)
const saveMove = (move: ComposerMove | null): void => saveSession(MOVE_KEY, move)
const readMovedDrafts = (): MovedDraft[] => readSession(LEFT_KEY) ?? []

const LOCAL_TOKENS = [FILE_TOKEN_START, CONV_TOKEN_START, NOTE_TOKEN_START, CANVAS_TOKEN_START]

/** This page is about to reload on another computer. */
let isLeaving = false
let isLanding = false

/** A pick in the computer menu of the composer whose draft is saved under `draftKey`. */
export async function openComputerFromComposer(pick: {
  hostId: string
  fromName: string
  draftKey: string | null
  projectName: string | null
}): Promise<void> {
  if (isTauriContext()) {
    toast.error(
      'Open Troupe Web (app.usetroupe.dev) to use another computer. This app runs chats on this computer.'
    )
    return
  }
  if (isLeaving) return
  isLeaving = true
  const { hostId, fromName, draftKey } = pick
  const draft = (draftKey && liveDrafts.get(draftKey)?.()) || { text: '', hasAttachments: false }
  if (draftKey && draft.text) {
    // The composer saves after a pause in typing; the reload would cut that off.
    const saved = await persistenceApi.write(draftKey, draft.text).catch(() => null)
    if (!saved?.success) {
      isLeaving = false
      toast.error(
        `Could not save your message on ${fromName}, so the other computer was not opened.`
      )
      return
    }
  }
  const stays = draft.hasAttachments || LOCAL_TOKENS.some((token) => draft.text.includes(token))
  saveMove({
    to: hostId,
    from: getActiveHostId(),
    fromName,
    draftKey,
    // A quick chat belongs to no project.
    projectName: draftKey === PersistenceKeys.lastLaunchDraft(UNASSIGNED) ? null : pick.projectName,
    text: stays ? '' : draft.text,
    stays
  })
  switchHost(hostId)
}

/** Opens New chat on the computer that was picked and puts the message there. */
export async function landComposerMove(): Promise<void> {
  const move = readMove()
  if (!move || isLeaving || isLanding) return
  if (getActiveHostId() !== move.to) {
    saveMove(null)
    return
  }
  isLanding = true
  try {
    await land(move)
  } finally {
    isLanding = false
  }
}

async function land(move: ComposerMove): Promise<void> {
  const { projects, activeProjectId, selectProject } = useProjectStore.getState()
  const same = projects.find((p) => p.name === move.projectName && p.path)
  const projectId = same?.id ?? resolveLaunchProject(projects, activeProjectId)?.projectId ?? null
  const hasLanded =
    !move.text.trim() || (await addToLaunchDraft(projectId ?? UNASSIGNED, move.text))
  saveMove(null)
  if (!hasLanded) {
    // The composer it was written in still has it.
    toast.error(`Could not bring your message along. It is still on ${move.fromName}.`)
    return
  }
  const { from, draftKey, text } = move
  if (draftKey && text) {
    saveSession(LEFT_KEY, [...readMovedDrafts(), { host: from, draftKey, text }])
  }
  if (projectId === null) {
    useQuickChatStore.getState().openLauncher()
  } else {
    if (projectId !== activeProjectId) selectProject(projectId)
    await waitForVisibleProject(projectId)
    const paneId = useWorkspaceStore.getState().activePaneId
    if (paneId) {
      useWorkspaceStore.getState().showAgentLauncher(paneId)
      if (move.text.trim()) announceRecoveredLaunchDraft({ projectId, paneId, text: move.text })
    }
  }
  if (move.stays) {
    toast.info(`Your message stayed on ${move.fromName}`, {
      description: 'It has files, chats, notes or canvas layers that only exist there.'
    })
  }
  void logFrontendError({
    level: 'info',
    source: 'troupe-connect.composerMove',
    message: `Opened New chat on the computer picked (message ${move.stays ? 'stayed' : 'moved'})`
  })
}

async function addToLaunchDraft(projectId: string, text: string): Promise<boolean> {
  const key = PersistenceKeys.lastLaunchDraft(projectId)
  try {
    const saved = await persistenceApi.read<string>(key)
    // What waits there is not known: writing now could replace it.
    if (!saved.success && saved.code !== 'KEY_NOT_FOUND') return false
    const held =
      saved.success && typeof saved.data === 'string' ? withoutMovedDraft(key, saved.data) : ''
    return (await persistenceApi.write(key, mergeRecoveredPrompt(held, text))).success
  } catch {
    return false
  }
}

/**
 * The saved draft a composer opens with. Empty when that message has moved to
 * another computer since: its copy here is deleted now.
 */
export function withoutMovedDraft(draftKey: string, saved: string): string {
  const host = getActiveHostId()
  const moved = readMovedDrafts()
  const rest = moved.filter((draft) => draft.host !== host || draft.draftKey !== draftKey)
  if (!saved || rest.length === moved.length) return saved
  saveSession(LEFT_KEY, rest.length > 0 ? rest : null)
  if (!moved.some((draft) => !rest.includes(draft) && draft.text === saved)) return saved
  void persistenceApi.delete(draftKey).catch(() => {})
  return ''
}

export function _resetComposerMoveForTesting(): void {
  isLeaving = false
  isLanding = false
  liveDrafts.clear()
  saveMove(null)
  saveSession(LEFT_KEY, null)
}
