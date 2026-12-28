import { PersistenceKeys } from '@shared/types/persistence.types'
import { useEffect, useRef } from 'react'
import { toast } from 'sonner'
import { launchChat } from '@/components/agents/launcher/launch-chat'
import type { ContentBlock } from '@/lib/acp-api'
import { persistenceApi } from '@/lib/api'
import { copyText } from '@/lib/copy-text'
import { announceRecoveredLaunchDraft } from '@/lib/launch-draft-recovery'
import { logFrontendError } from '@/lib/log-api'
import { isTauriContext } from '@/lib/tauri-runtime'
import { landComposerMove } from '@/lib/troupe-connect/composer-move'
import {
  popPendingLaunchForActiveHost,
  provisionGithubRepoForLaunch,
  resolveLaunchProject
} from '@/lib/troupe-connect/launch-handoff'
import {
  isCrossHostLaunchIntentExpired,
  saveCrossHostLaunchIntent,
  useTroupeConnectStore
} from '@/lib/troupe-connect/store'
import { useWebAuthGateOk } from '@/lib/web-auth-gate'
import { useAcpStore } from '@/stores/acp-store'
import { useProjectStore } from '@/stores/project-store'
import { useWorkspaceStore } from '@/stores/workspace-store'

const SOURCE = 'use-troupe-connect-boot'

/**
 * What an aborted launch put back: the prompt text, its attached context.
 * `recoveryText` is set when the prompt text could not be stored anywhere; the
 * toast then offers it for copying instead of claiming it was kept.
 */
interface KeptLaunch {
  text: boolean
  context: boolean
  recoveryText?: string
}

const COPY_HINT = 'Your prompt could not be saved; use Copy prompt to keep it.'

/** Toast copy for a launch that timed out, saying only what was really kept. */
export function expiredLaunchMessage(kept: KeptLaunch, hadContext: boolean): string {
  const base = 'The chat launch timed out and was not started.'
  const contextLost = hadContext && !kept.context
  if (kept.text && contextLost) {
    return `${base} Your prompt was kept, but its attached context was not; add it again.`
  }
  if (kept.text) return `${base} Your prompt was kept.`
  if (kept.recoveryText) {
    return contextLost
      ? `${base} ${COPY_HINT} Its attached context could not be kept; add it again.`
      : `${base} ${COPY_HINT}`
  }
  if (kept.context) return `${base} Its attached context was kept.`
  if (contextLost) return `${base} Its attached context could not be kept; add it again.`
  return base
}

/** Show an abort toast; an unsaved prompt stays reachable through a Copy action. */
function abortToast(message: string, kept: KeptLaunch, alreadyHinted = false): void {
  const recoveryText = kept.recoveryText
  if (!recoveryText) {
    toast.error(message)
    return
  }
  toast.error(alreadyHinted ? message : `${message} ${COPY_HINT}`, {
    duration: 30_000,
    action: { label: 'Copy prompt', onClick: () => void copyText(recoveryText) }
  })
}

/**
 * Boot-time Troupe Connect synchronization mounted on both renderer roots
 * (`App.tsx` and `TauriApp.tsx`):
 *
 * 1. Hydrates any persisted Troupe Connect session, fleet computers
 *    (`savedHostsStore`), and accessible GitHub repositories.
 * 2. Resumes any pending cross-computer launch intent (`CrossHostLaunchIntent`)
 *    once the destination host is authenticated and agent configs are ready.
 * 3. Opens New chat on the computer picked under a composer (`composer-move`).
 */
export function useTroupeConnectBoot(): void {
  const webAuthGateOk = useWebAuthGateOk()
  const agentConfigs = useAcpStore((s) => s.agentConfigs)
  const selectedAgentConfigId = useAcpStore((s) => s.selectedAgentConfigId)
  const activeProjectId = useProjectStore((s) => s.activeProjectId)
  const projects = useProjectStore((s) => s.projects)
  const isProjectsLoaded = useProjectStore((s) => s.isLoaded)
  const consumedRef = useRef(false)

  useEffect(() => {
    void useTroupeConnectStore.getState().initialize()
  }, [])

  useEffect(() => {
    if (isTauriContext() || !webAuthGateOk || !isProjectsLoaded) return
    void landComposerMove()
  }, [webAuthGateOk, isProjectsLoaded])

  useEffect(() => {
    if (consumedRef.current) return
    if (!isTauriContext() && !webAuthGateOk) return
    if (!isProjectsLoaded) return
    if (agentConfigs.length === 0 && !selectedAgentConfigId) return

    const intent = popPendingLaunchForActiveHost()
    if (!intent) return
    consumedRef.current = true

    void (async () => {
      let placeholderId: string | null = null
      const fallbackProject = resolveLaunchProject(projects, activeProjectId)
      // A repository-targeted intent owns no project until provisioning
      // resolves one; the fallback project is unrelated to it and its saved
      // launcher draft must not be overwritten.
      let resolvedProjectId: string | null = intent.repoFullName
        ? null
        : (fallbackProject?.projectId ?? null)

      // Put the prompt text into the project's launcher draft and, when that
      // launcher is already mounted, into its composer. False when the write
      // did not land.
      const keepDraftInComposer = async (projectId: string, draft: string): Promise<boolean> => {
        let written = false
        try {
          const result = await persistenceApi.write(
            PersistenceKeys.lastLaunchDraft(projectId),
            draft
          )
          written = result.success
        } catch {
          written = false
        }
        if (!written) {
          void logFrontendError({
            level: 'warn',
            source: SOURCE,
            message: 'Could not save the recovered launch prompt to the launcher draft'
          })
          return false
        }
        if (useProjectStore.getState().activeProjectId !== projectId) {
          useProjectStore.getState().selectProject(projectId)
        }
        const activePaneId = useWorkspaceStore.getState().activePaneId
        if (activePaneId) {
          useWorkspaceStore.getState().showAgentLauncher(activePaneId)
          announceRecoveredLaunchDraft({ projectId, paneId: activePaneId, text: draft })
        }
        return true
      }

      // The launcher composer keeps only text, so attached context blocks
      // cannot be put back; a re-queued intent keeps everything. An expired
      // intent is never re-queued: it would only time out again. When neither
      // holds, the text is handed to the toast for copying.
      const restorePromptOnAbort = async (requeue = true): Promise<KeptLaunch> => {
        const draft = (intent.displayPromptText ?? intent.promptText).trim()
        const hasContext = (intent.contextBlocks?.length ?? 0) > 0
        if (draft.length === 0 && !hasContext) return { text: false, context: false }
        if (resolvedProjectId && draft.length > 0) {
          if (await keepDraftInComposer(resolvedProjectId, draft)) {
            return { text: true, context: false }
          }
        }
        if (requeue && saveCrossHostLaunchIntent(intent)) {
          consumedRef.current = false
          return { text: draft.length > 0, context: hasContext }
        }
        return {
          text: false,
          context: false,
          ...(draft.length > 0 ? { recoveryText: draft } : {})
        }
      }

      if (isCrossHostLaunchIntentExpired(intent)) {
        const kept = await restorePromptOnAbort(false)
        abortToast(expiredLaunchMessage(kept, (intent.contextBlocks?.length ?? 0) > 0), kept, true)
        return
      }

      try {
        let projectId = fallbackProject?.projectId ?? null
        let projectPath = fallbackProject?.projectPath ?? null

        if (intent.repoFullName) {
          const reply = await provisionGithubRepoForLaunch({
            repoFullName: intent.repoFullName,
            baseBranch: intent.baseBranch
          })
          projectId = reply.projectId
          projectPath = reply.projectPath
          resolvedProjectId = projectId
        }

        if (!projectId || !projectPath) {
          abortToast(
            'Select a GitHub repository or open a folder on this computer first.',
            await restorePromptOnAbort()
          )
          return
        }
        resolvedProjectId = projectId

        const configId =
          (intent.configId && agentConfigs.some((c) => c.id === intent.configId)
            ? intent.configId
            : null) ??
          selectedAgentConfigId ??
          agentConfigs[0]?.id ??
          null

        if (!configId) {
          abortToast(
            'Configure an agent on this computer to start the chat.',
            await restorePromptOnAbort()
          )
          return
        }

        const wireBlocks: ContentBlock[] = [
          ...(intent.promptText.trim().length > 0
            ? [{ type: 'text' as const, text: intent.promptText }]
            : []),
          ...(intent.contextBlocks ?? [])
        ]
        const displaySource = intent.displayPromptText ?? intent.promptText
        const displayBlocks: ContentBlock[] =
          displaySource.trim().length > 0
            ? [{ type: 'text' as const, text: displaySource }]
            : wireBlocks

        const launched = launchChat({
          configId,
          projectId,
          surface: { kind: 'pane' },
          checkout: { launchCwd: projectPath },
          newWorktree: intent.createWorktree
            ? { projectRoot: projectPath, baseBranch: intent.baseBranch }
            : undefined,
          placeholder: {
            initialUserBlocks: displayBlocks.length > 0 ? displayBlocks : undefined
          },
          beforeStart: async () => ({
            blocks: wireBlocks.length > 0 ? wireBlocks : null
          })
        })
        placeholderId = launched.placeholderId
        await launched.started
      } catch (err) {
        // Only a launch that is not ready yet goes back in the queue; a failed
        // clone or start would run again on every project or agent change.
        const kept: KeptLaunch =
          !placeholderId || !useAcpStore.getState().sessions[placeholderId]
            ? await restorePromptOnAbort(false)
            : { text: false, context: false }
        const msg = err instanceof Error ? err.message : String(err)
        abortToast(msg, kept)
        void logFrontendError({
          level: 'error',
          source: SOURCE,
          message: `Cross-computer launch failed: ${msg}`
        })
      }
    })()
  }, [
    webAuthGateOk,
    isProjectsLoaded,
    agentConfigs,
    selectedAgentConfigId,
    activeProjectId,
    projects
  ])
}
