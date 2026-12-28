package dev.usetroupe.android.feature.settings.skills

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ListRow
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.RowWeight
import dev.usetroupe.android.core.design.SearchField
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.settings.ComputerLead
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.SettingsListFrame

/** @param path the skill's `SKILL.md` on the computer */
@Immutable
data class SettingsSkill(val name: String, val description: String, val path: String)

@Immutable
sealed interface SkillsList {
    data object Loading : SkillsList

    data object Failed : SkillsList

    /** @param projectName whose skills [project] are; null without a project */
    data class Ready(val projectName: String?, val project: List<SettingsSkill>, val global: List<SettingsSkill>) : SkillsList {
        /** What the filter leaves: [words] in the name or the description. */
        fun matching(words: String): Ready {
            val wanted = words.trim()
            if (wanted.isEmpty()) return this
            fun List<SettingsSkill>.kept() = filter { it.name.contains(wanted, ignoreCase = true) || it.description.contains(wanted, ignoreCase = true) }
            return copy(project = project.kept(), global = global.kept())
        }

        val isEmpty: Boolean get() = project.isEmpty() && global.isEmpty()
    }
}

@Immutable
data class SkillsUiState(val computer: SettingsComputer? = null, val filter: String = "", val list: SkillsList = SkillsList.Loading)

sealed interface SkillsEvent {
    data class Filter(val words: String) : SkillsEvent

    data object Retry : SkillsEvent
}

object SkillsCopy {
    const val TITLE = "Skills"
    const val LEAD = "Type / in a chat to use one."
    const val SEARCH = "Search skills"
    const val GLOBAL = "In every project"
    const val IN_PROJECT = "Only in {name}"
    const val NONE = "No skills yet. Agents find them in .agents/skills of a project or of your home folder."
    const val NO_MATCH = "No skill matches \"{words}\"."
    const val FAILED = "Could not read the skills."
    const val RETRY = "Try again"
    const val FILE = "File"
}

/** Settings, Skills: what agents on the computer can use, to look at. A tap shows all of a skill's words. */
@Composable
fun SkillsScreen(state: SkillsUiState, onBack: () -> Unit, onEvent: (SkillsEvent) -> Unit) {
    var open by remember { mutableStateOf<SettingsSkill?>(null) }
    val list = state.list
    val shown = remember(list, state.filter) { (list as? SkillsList.Ready)?.matching(state.filter) }
    Box(Modifier.fillMaxSize()) {
        SettingsListFrame(SkillsCopy.TITLE, onBack) {
            state.computer?.let { computer -> item { ComputerLead(computer, SkillsCopy.LEAD) } }
            when (list) {
                SkillsList.Loading -> Unit
                SkillsList.Failed -> {
                    item { RowNote(SkillsCopy.FAILED) }
                    item { SheetRow(SkillsCopy.RETRY, onClick = { onEvent(SkillsEvent.Retry) }) }
                }
                is SkillsList.Ready -> if (list.isEmpty) {
                    item { RowNote(SkillsCopy.NONE) }
                } else {
                    item {
                        SearchField(state.filter, { onEvent(SkillsEvent.Filter(it)) }, SkillsCopy.SEARCH, SkillsCopy.SEARCH, Modifier.padding(bottom = 6.dp))
                    }
                    if (shown?.isEmpty == true) item { RowNote(SkillsCopy.NO_MATCH.replace("{words}", state.filter.trim())) }
                    skills(SkillsCopy.IN_PROJECT.replace("{name}", list.projectName.orEmpty()), shown?.project.orEmpty()) { open = it }
                    skills(SkillsCopy.GLOBAL, shown?.global.orEmpty()) { open = it }
                }
            }
        }
        SheetHost(open) { skill -> SkillSheet(skill) { open = null } }
    }
}

private fun LazyListScope.skills(label: String, skills: List<SettingsSkill>, onOpen: (SettingsSkill) -> Unit) {
    if (skills.isEmpty()) return
    item(key = label) { SectionLabel(label, count = skills.size) }
    items(skills, key = { "$label:${it.path}" }) { skill ->
        ListRow(skill.name, { onOpen(skill) }, weight = RowWeight.Old, quiet = skill.description.takeIf { it.isNotBlank() })
    }
}

@Composable
private fun SkillSheet(skill: SettingsSkill, onDismiss: () -> Unit) {
    TroupeMobileSheet(visible = true, onDismissRequest = onDismiss, title = skill.name, bodyPadding = PaddingValues(0.dp), bodySpacing = 0.dp) {
        if (skill.description.isNotBlank()) RowNote(skill.description)
        SheetRow(SkillsCopy.FILE, subtitle = skill.path)
    }
}
