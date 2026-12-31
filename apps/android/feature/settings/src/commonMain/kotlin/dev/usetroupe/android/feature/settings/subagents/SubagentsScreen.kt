package dev.usetroupe.android.feature.settings.subagents

import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSwitchRow
import dev.usetroupe.android.core.model.SubagentSettings
import dev.usetroupe.android.feature.settings.ComputerLead
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.SettingsCopy
import dev.usetroupe.android.feature.settings.SettingsPageFrame
import dev.usetroupe.android.feature.settings.WatchOnlyCard

/** @param asksLess a saved kind does not ask, so turning subagents on needs the right to approve */
@Immutable
data class SubagentRules(
    val on: Boolean,
    val atOnce: Int,
    val levels: Int,
    val profiles: List<SubagentKind> = emptyList(),
    val asksLess: Boolean = false,
)

/** One kind of subagent. [detail] says its agent, its model and whether it asks. */
@Immutable
data class SubagentKind(val id: String, val name: String, val detail: String)

sealed interface SubagentsPage {
    data object Loading : SubagentsPage

    data object Failed : SubagentsPage

    /** The computer's Troupe is older than this page, or runs without subagents. */
    data object TooOld : SubagentsPage

    @Immutable
    data class Ready(val rules: SubagentRules) : SubagentsPage
}

@Immutable
data class SubagentsUiState(
    val computer: SettingsComputer? = null,
    val page: SubagentsPage = SubagentsPage.Loading,
    /** Why the last change did not happen. */
    val notSaved: String? = null,
)

sealed interface SubagentsEvent {
    data class SetOn(val on: Boolean) : SubagentsEvent

    data class SetAtOnce(val count: Int) : SubagentsEvent

    data class SetLevels(val count: Int) : SubagentsEvent

    data object Retry : SubagentsEvent
}

object SubagentsCopy {
    const val TITLE = "Subagents"
    const val ON = "Agents can start subagents"
    const val ON_DETAIL = "They work side by side and report back"
    const val AT_ONCE = "Working at once"
    const val LEVELS = "Levels deep"
    const val LEVELS_DETAIL = "A subagent may start its own"
    const val LEVELS_ONE = "A subagent may not start its own"
    const val FEWER = "Fewer"
    const val MORE = "More"
    const val PROFILES = "Kinds of subagents"
    const val PROFILES_NOTE = "Change them in Troupe on {name}."
    const val ASKS = "asks first"
    const val ASKS_NOT = "does not ask"
    const val OFF = "off"
    const val NOT_INSTALLED = "not installed"

    const val FAILED = "The computer did not send its subagent settings."
    const val RETRY = "Try again"
    const val TOO_OLD = "Troupe on {name} is too old for this page, or runs without subagents."
    const val NOT_SAVED = "The computer did not save this. Try again."
    const val MAY_NOT_APPROVE = "Turning this on needs the right to approve, and this phone does not have it on {name}. Turn it on there."
}

/** Settings, Subagents: whether agents may start others, how many and how deep. */
@Composable
fun SubagentsScreen(state: SubagentsUiState, onBack: () -> Unit, onAskForAccess: () -> Unit, onEvent: (SubagentsEvent) -> Unit) =
    SettingsPageFrame(SubagentsCopy.TITLE, onBack) {
        val computer = state.computer ?: return@SettingsPageFrame
        ComputerLead(computer)
        WatchOnlyCard(computer.watch, onAskForAccess)
        when (val page = state.page) {
            SubagentsPage.Loading -> Unit
            SubagentsPage.Failed -> {
                RowNote(SubagentsCopy.FAILED)
                SheetRow(SubagentsCopy.RETRY, onClick = { onEvent(SubagentsEvent.Retry) })
            }
            SubagentsPage.TooOld -> RowNote(SettingsCopy.named(SubagentsCopy.TOO_OLD, computer.name))
            is SubagentsPage.Ready -> Rules(page.rules, computer, state.notSaved, onEvent)
        }
    }

@Composable
private fun Rules(rules: SubagentRules, computer: SettingsComputer, notSaved: String?, onEvent: (SubagentsEvent) -> Unit) {
    SheetSwitchRow(
        SubagentsCopy.ON,
        rules.on,
        { onEvent(SubagentsEvent.SetOn(it)) },
        subtitle = SubagentsCopy.ON_DETAIL,
        enabled = computer.canChange,
    )
    val mayNot = SettingsCopy.named(SubagentsCopy.MAY_NOT_APPROVE, computer.name).takeIf { !rules.on && rules.asksLess && computer.canChange && !computer.mayApprove }
    if (mayNot != null) RowNote(mayNot)
    if (notSaved != null && notSaved != mayNot) RowNote(notSaved, Modifier.semantics { liveRegion = LiveRegionMode.Polite })
    Stepper(SubagentsCopy.AT_ONCE, null, rules.atOnce, SubagentSettings.RUNNING, rules.on, computer.canChange) { onEvent(SubagentsEvent.SetAtOnce(it)) }
    Stepper(
        SubagentsCopy.LEVELS,
        if (rules.levels == 1) SubagentsCopy.LEVELS_ONE else SubagentsCopy.LEVELS_DETAIL,
        rules.levels,
        SubagentSettings.DEPTH,
        rules.on,
        computer.canChange,
    ) { onEvent(SubagentsEvent.SetLevels(it)) }
    if (rules.profiles.isNotEmpty()) {
        SectionLabel(SubagentsCopy.PROFILES)
        rules.profiles.forEach { SheetRow(it.name, subtitle = it.detail) }
        RowNote(SettingsCopy.named(SubagentsCopy.PROFILES_NOTE, computer.name))
    }
}

/** A number between two buttons. Dimmed while [on] is false: it then changes nothing. */
@Composable
private fun Stepper(
    title: String,
    detail: String?,
    value: Int,
    range: IntRange,
    on: Boolean,
    canChange: Boolean,
    onChange: (Int) -> Unit,
) {
    val enabled = on && canChange
    SheetRow(
        title,
        Modifier.alpha(if (on) 1f else 0.5f),
        subtitle = detail,
        end = {
            val dim = Modifier.alpha(if (canChange || !on) 1f else 0.5f)
            Row(verticalAlignment = Alignment.CenterVertically) {
                Step(TroupeIcons.Minus, "${SubagentsCopy.FEWER}: $title", dim, enabled && value > range.first) { onChange(value - 1) }
                Text(
                    "$value",
                    style = TroupeTheme.typography.numeric.copy(fontWeight = FontWeight.Medium),
                    color = TroupeTheme.colors.foreground,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.widthIn(min = 18.dp).semantics {
                        contentDescription = "$title: $value"
                        liveRegion = LiveRegionMode.Polite
                    },
                )
                Step(TroupeIcons.Plus, "${SubagentsCopy.MORE}: $title", dim, enabled && value < range.last) { onChange(value + 1) }
            }
        },
    )
}

@Composable
private fun Step(icon: ImageVector, label: String, modifier: Modifier, enabled: Boolean, onClick: () -> Unit) =
    TroupeIconButton(icon, label, onClick, modifier, enabled = enabled, size = 44.dp)
