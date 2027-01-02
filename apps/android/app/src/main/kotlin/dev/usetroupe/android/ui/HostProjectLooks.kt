package dev.usetroupe.android.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.usetroupe.android.core.design.ProjectLook
import dev.usetroupe.android.core.design.ProjectLooks
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.session.HostWorkspace

/** The projects of one computer as [workspace] knows them: another computer has icons of its own. */
class HostProjectLooks(private val workspace: HostWorkspace) : ProjectLooks {
    @Composable
    override fun of(projectId: String): ProjectLook {
        val icon by remember(workspace, projectId) { workspace.projectIcon(ProjectId(projectId)) }.collectAsStateWithLifecycle()
        val projects by workspace.projects.collectAsStateWithLifecycle()
        return ProjectLook(icon?.dataUri, projects.projects.firstOrNull { it.id.value == projectId }?.color)
    }
}
