package dev.usetroupe.android.feature.settings.projects

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Modifier
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.RowTile
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.settings.ComputerLead
import dev.usetroupe.android.feature.settings.FormSheetPadding
import dev.usetroupe.android.feature.settings.MarkText
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.SettingsCopy
import dev.usetroupe.android.feature.settings.SettingsField
import dev.usetroupe.android.feature.settings.SettingsListFrame
import dev.usetroupe.android.feature.settings.SettingsPageFrame
import dev.usetroupe.android.feature.settings.WatchOnlyCard

@Immutable
data class SettingsProject(
    val id: String,
    val name: String,
    /** Null: a project without a folder. It cannot be the default. */
    val path: String?,
    /** Where a phone or browser starts that has not picked a project itself. */
    val isDefault: Boolean = false,
)

/** The name being edited, with the computer's refusal when it said no. */
@Immutable
data class ProjectRename(val projectId: String, val value: String, val saving: Boolean = false, val error: String? = null)

@Immutable
data class ProjectsUiState(
    val computer: SettingsComputer? = null,
    /** Null until the computer has sent its list. */
    val projects: List<SettingsProject>? = null,
    val rename: ProjectRename? = null,
    /** Why the last change did not happen, when no sheet is open to say it. */
    val notSaved: String? = null,
)

sealed interface ProjectsEvent {
    data class StartRename(val projectId: String) : ProjectsEvent

    data class NameChange(val value: String) : ProjectsEvent

    data object SaveRename : ProjectsEvent

    data object CancelRename : ProjectsEvent

    data class MakeDefault(val projectId: String) : ProjectsEvent
}

object ProjectsCopy {
    const val TITLE = "Projects"
    const val PROJECT = "Project"
    const val NONE = "No projects yet. Open a folder in Troupe on {name}."
    const val DEFAULT = "Default"
    const val NAME = "Name"
    const val FOLDER = "Folder"
    const val NO_FOLDER = "None"
    const val DEFAULT_PROJECT = "Default project"
    const val MAKE_DEFAULT = "Make this the default project"
    const val DEFAULT_DETAIL = "A phone or browser that has not picked a project starts here."
    const val RENAME = "Rename project"
    const val NAME_EMPTY = "Give the project a name."
    const val NOT_SAVED = "The computer did not save this. Try again."
}

/** Settings, Projects: every project of the computer with its folder. */
@Composable
fun ProjectsScreen(state: ProjectsUiState, onBack: () -> Unit, onOpen: (projectId: String) -> Unit, onAskForAccess: () -> Unit) =
    SettingsListFrame(ProjectsCopy.TITLE, onBack) {
        val computer = state.computer ?: return@SettingsListFrame
        item { ComputerLead(computer) }
        item { WatchOnlyCard(computer.watch, onAskForAccess) }
        if (state.projects?.isEmpty() == true) item { RowNote(SettingsCopy.named(ProjectsCopy.NONE, computer.name)) }
        items(state.projects.orEmpty(), key = { it.id }) { project ->
            SheetRow(
                project.name,
                subtitle = project.path,
                leading = { ProjectTile(project.name) },
                value = ProjectsCopy.DEFAULT.takeIf { project.isDefault },
                chevron = true,
                onClick = { onOpen(project.id) },
            )
        }
    }

@Composable
private fun ProjectTile(name: String) = RowTile {
    MarkText(
        name.firstOrNull { it.isLetterOrDigit() }?.uppercase() ?: "?",
        TroupeTheme.typography.control,
        TroupeTheme.colors.secondaryForeground,
    )
}

/** A project's page before the computer has sent its projects: whose it is, and the way back. */
@Composable
fun ProjectNotThereYetScreen(state: ProjectsUiState, onBack: () -> Unit) =
    SettingsPageFrame(ProjectsCopy.PROJECT, onBack) { state.computer?.let { ComputerLead(it) } }

/**
 * One project: its name, its folder and whether it is the default.
 *
 * @param accounts the rows that say which login its chats start on
 */
@Composable
fun ProjectScreen(
    state: ProjectsUiState,
    project: SettingsProject,
    onBack: () -> Unit,
    onAskForAccess: () -> Unit,
    accounts: @Composable () -> Unit = {},
    onEvent: (ProjectsEvent) -> Unit,
) {
    val canChange = state.computer?.canChange == true
    Box(Modifier.fillMaxSize()) {
        SettingsPageFrame(project.name, onBack) {
            WatchOnlyCard(state.computer?.watch, onAskForAccess)
            val rename = { onEvent(ProjectsEvent.StartRename(project.id)) }
            SheetRow(ProjectsCopy.NAME, subtitle = project.name, chevron = canChange, onClick = rename.takeIf { canChange })
            SheetRow(ProjectsCopy.FOLDER, subtitle = project.path ?: ProjectsCopy.NO_FOLDER)
            accounts()
            if (project.isDefault) {
                SheetRow(ProjectsCopy.DEFAULT_PROJECT, subtitle = ProjectsCopy.DEFAULT_DETAIL)
            } else if (project.path != null && canChange) {
                SheetRow(
                    ProjectsCopy.MAKE_DEFAULT,
                    subtitle = ProjectsCopy.DEFAULT_DETAIL,
                    onClick = { onEvent(ProjectsEvent.MakeDefault(project.id)) },
                )
            }
            state.notSaved?.let { RowNote(it) }
        }
        SheetHost(state.rename) { RenameSheet(it, onEvent) }
    }
}

@Composable
private fun RenameSheet(rename: ProjectRename, onEvent: (ProjectsEvent) -> Unit) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ProjectsEvent.CancelRename) },
        title = ProjectsCopy.RENAME,
        bodyPadding = FormSheetPadding,
    ) {
        SettingsField(
            value = rename.value,
            onValueChange = { onEvent(ProjectsEvent.NameChange(it)) },
            label = ProjectsCopy.NAME,
            enabled = !rename.saving,
            onSubmit = { onEvent(ProjectsEvent.SaveRename) },
        )
        rename.error?.let { Text(it, style = TroupeTheme.typography.listSecond, color = TroupeTheme.colors.destructive) }
        TroupeButton(
            SettingsCopy.SAVE,
            { onEvent(ProjectsEvent.SaveRename) },
            Modifier.fillMaxWidth(),
            size = TroupeButtonSize.Phone,
            enabled = !rename.saving,
        )
    }
}
