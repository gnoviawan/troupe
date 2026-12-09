import { useEffect, useRef } from 'react'
import { toast } from 'sonner'
import { launchChat } from '@/components/agents/launcher/launch-chat'
import { logFrontendError } from '@/lib/log-api'
import { isTauriContext } from '@/lib/tauri-runtime'
import {
  popPendingLaunchForActiveHost,
  provisionGithubRepoForLaunch
} from '@/lib/troupe-connect/launch-handoff'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { useWebAuthGateOk } from '@/lib/web-auth-gate'
import { useAcpStore } from '@/stores/acp-store'
import { useProjectStore } from '@/stores/project-store'

const SOURCE = 'use-troupe-connect-boot'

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
      try {
        let projectId = activeProjectId
        let projectPath =
          projects.find((p) => p.id === activeProjectId)?.path ?? projects[0]?.path ?? null

        if (intent.repoFullName) {
          const reply = await provisionGithubRepoForLaunch({
            repoFullName: intent.repoFullName,
            baseBranch: intent.baseBranch
          })
          projectId = reply.projectId
          projectPath = reply.projectPath
        } else if (!projectId && projects[0]) {
          projectId = projects[0].id
          projectPath = projects[0].path ?? null
        }

        if (!projectId || !projectPath) {
          toast.error('Select a GitHub repository or open a folder on this computer first.')
          return
        }

        const configId =
          (intent.configId && agentConfigs.some((c) => c.id === intent.configId)
            ? intent.configId
            : null) ??
          selectedAgentConfigId ??
          agentConfigs[0]?.id ??
          null

        if (!configId) {
          toast.error('Configure an agent on this computer to start the chat.')
          return
        }

        const blocks =
          intent.promptText.trim().length > 0
            ? [{ type: 'text' as const, text: intent.promptText }]
            : []

        const { started } = launchChat({
          configId,
          projectId,
          surface: { kind: 'pane' },
          checkout: { launchCwd: projectPath },
          newWorktree: intent.createWorktree
            ? { projectRoot: projectPath, baseBranch: intent.baseBranch }
            : undefined,
          placeholder: {
            initialUserBlocks: blocks.length > 0 ? blocks : undefined
          },
          beforeStart: async () => ({
            blocks: blocks.length > 0 ? blocks : null
          })
        })
        await started
      } catch (err) {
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
