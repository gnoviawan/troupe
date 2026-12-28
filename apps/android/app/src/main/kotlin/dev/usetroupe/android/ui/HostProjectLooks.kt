package dev.usetroupe.android.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.design.ProjectLook
import dev.usetroupe.android.core.design.ProjectLooks
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.session.HostWorkspace
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map

/** The projects of one computer as [workspace] knows them: another computer has icons of its own. */
class HostProjectLooks(private val workspace: HostWorkspace) : ProjectLooks {
    @Composable
    override fun of(projectId: String): ProjectLook {
        val icon by remember(workspace, projectId) { workspace.projectIcon(ProjectId(projectId)) }.collectAsStateWithLifecycle()
        val color by remember(workspace, projectId) { workspace.projects.map { it.colorOf(projectId) }.distinctUntilChanged() }
            .collectAsStateWithLifecycle(workspace.projects.value.colorOf(projectId))
        return ProjectLook(icon?.dataUri, color)
    }

    private fun ProjectsState.colorOf(id: String) = projects.firstOrNull { it.id.value == id }?.color
}
