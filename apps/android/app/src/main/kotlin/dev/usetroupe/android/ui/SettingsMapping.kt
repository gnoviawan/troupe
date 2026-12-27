package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.workspace.AgentSkill
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.feature.chat.composer.spacedCode
import dev.usetroupe.android.feature.hosts.ChangesRequestStatus
import dev.usetroupe.android.feature.hosts.DeviceChangesBannerUi
import dev.usetroupe.android.feature.hosts.HostsLogic
import dev.usetroupe.android.feature.settings.SettingsCopy
import dev.usetroupe.android.feature.settings.SettingsRow
import dev.usetroupe.android.feature.settings.WatchOnly
import dev.usetroupe.android.feature.settings.projects.SettingsProject
import dev.usetroupe.android.feature.settings.skills.SettingsSkill
import dev.usetroupe.android.feature.settings.skills.SkillsList
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.mapLatest

/** What the computer says, in the words of Settings. */
object SettingsMapping {
    /** The one line of a phone that can only look, with the request to change that when the computer takes one. */
    fun watchOnly(changes: DeviceChangesBannerUi?, computerName: String): WatchOnly = when (changes?.status) {
        ChangesRequestStatus.Available -> WatchOnly(ask = SettingsCopy.WATCH_ASK)
        ChangesRequestStatus.Asking -> WatchOnly(SettingsCopy.named(SettingsCopy.WATCH_ASKING, computerName))
        ChangesRequestStatus.Requested ->
            WatchOnly(SettingsCopy.named(SettingsCopy.WATCH_WAITING, computerName), code = changes.code?.let(::spacedCode))
        ChangesRequestStatus.Refused -> WatchOnly(
            HostsLogic.changesStatusLine(ChangesRequestStatus.Refused, changes.refusal, computerName),
            ask = SettingsCopy.WATCH_ASK_AGAIN.takeIf { changes.canAsk },
        )
        // An approval lands as a link that can change things, so until then the card stays as it was.
        ChangesRequestStatus.Approved, ChangesRequestStatus.None, null ->
            WatchOnly(SettingsCopy.named(SettingsCopy.WATCH_ONLY_HOW, computerName))
    }

    fun projects(state: ProjectsState): List<SettingsProject>? = if (!state.loaded) null else state.selectable.map {
        SettingsProject(it.id.value, it.name, it.path, isDefault = it.id == state.defaultProjectId)
    }

    val projectsRow: ComputerRowSource = { ws ->
        ws.projects.map { state -> SettingsRow(projects(state)?.size?.toString()) }.distinctUntilChanged()
    }

    fun skills(read: WorkspaceResult<List<AgentSkill>>, projectName: String?): SkillsList = when (read) {
        is WorkspaceResult.Failed -> SkillsList.Failed
        is WorkspaceResult.Ok -> {
            val (ofProject, everywhere) = read.value.partition { it.scope == PROJECT_SCOPE }
            SkillsList.Ready(projectName, ofProject.map(::skill), everywhere.map(::skill))
        }
    }

    /** As many as the page lists. A computer from before the skills route has no row. */
    @OptIn(ExperimentalCoroutinesApi::class)
    val skillsRow: ComputerRowSource = { ws ->
        ws.projects.filter { it.loaded }.map { it.activeProject?.path }.distinctUntilChanged().mapLatest { root ->
            when (val read = ws.files.skills(root)) {
                is WorkspaceResult.Ok -> SettingsRow(read.value.size.takeIf { it > 0 }?.toString() ?: "None")
                is WorkspaceResult.Failed -> if (read.code == WorkspaceCodes.ROUTE_REFUSED) null else SettingsRow()
            }
        }
    }

    private fun skill(skill: AgentSkill) = SettingsSkill(skill.name, skill.description, skill.path)

    private const val PROJECT_SCOPE = "project"
}
