import { PersistenceKeys } from '@shared/types/persistence.types'
import { useEffect, useRef } from 'react'
import { toast } from 'sonner'
import { launchChat } from '@/components/agents/launcher/launch-chat'
import type { ContentBlock } from '@/lib/acp-api'
import { persistenceApi } from '@/lib/api'
import { logFrontendError } from '@/lib/log-api'
import { isTauriContext } from '@/lib/tauri-runtime'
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

/** What an aborted launch put back: the prompt text, its attached context. */
interface KeptLaunch {
  text: boolean
  context: boolean
}

/** Toast copy for a launch that timed out, saying only what was really kept. */
export function expiredLaunchMessage(kept: KeptLaunch, hadContext: boolean): string {
  const base = 'The chat launch timed out and was not started.'
  const contextLost = hadContext && !kept.context
  if (kept.text && contextLost) {
    return `${base} Your prompt was kept, but its attached context was not; add it again.`
  }
  if (kept.text) return `${base} Your prompt was kept.`
  if (kept.context) return `${base} Its attached context was kept.`
  if (contextLost) return `${base} Its attached context could not be kept; add it again.`
  return base
}

/**
 * Boot-time Troupe Connect synchronization mounted on both renderer roots
 * (`App.tsx` and `TauriApp.tsx`):
 *
 * 1. Hydrates any persisted Troupe Connect session, fleet computers
 *    (`savedHostsStore`), and accessible GitHub repositories.
 * 2. Resumes any pending cross-computer launch intent (`CrossHostLaunchIntent`)
 *    once the destination host is authenticated and agent configs are ready.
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
      let resolvedProjectId: string | null = fallbackProject?.projectId ?? null

      // The launcher composer keeps only text, so attached context blocks
      // cannot be put back; a re-queued intent keeps everything. An expired
      // intent is never re-queued: it would only time out again.
      const restorePromptOnAbort = async (requeue = true): Promise<KeptLaunch> => {
        const draft = (intent.displayPromptText ?? intent.promptText).trim()
        const hasContext = (intent.contextBlocks?.length ?? 0) > 0
        if (draft.length === 0 && !hasContext) return { text: false, context: false }
        if (resolvedProjectId) {
          if (draft.length === 0) return { text: false, context: false }
          try {
            await persistenceApi.write(PersistenceKeys.lastLaunchDraft(resolvedProjectId), draft)
          } catch {
            // Ignore persistence write failures during recovery
          }
          if (useProjectStore.getState().activeProjectId !== resolvedProjectId) {
            useProjectStore.getState().selectProject(resolvedProjectId)
          }
          const activePaneId = useWorkspaceStore.getState().activePaneId
          if (activePaneId) {
            useWorkspaceStore.getState().showAgentLauncher(activePaneId)
          }
          return { text: true, context: false }
        }
        if (!requeue) return { text: false, context: false }
        saveCrossHostLaunchIntent(intent)
        consumedRef.current = false
        return { text: draft.length > 0, context: hasContext }
      }

      if (isCrossHostLaunchIntentExpired(intent)) {
        const kept = await restorePromptOnAbort(false)
        toast.error(expiredLaunchMessage(kept, (intent.contextBlocks?.length ?? 0) > 0))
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
          await restorePromptOnAbort()
          toast.error('Select a GitHub repository or open a folder on this computer first.')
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
          await restorePromptOnAbort()
          toast.error('Configure an agent on this computer to start the chat.')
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
        if (!placeholderId || !useAcpStore.getState().sessions[placeholderId]) {
          await restorePromptOnAbort()
        }
        const msg = err instanceof Error ? err.message : String(err)
        toast.error(msg)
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
