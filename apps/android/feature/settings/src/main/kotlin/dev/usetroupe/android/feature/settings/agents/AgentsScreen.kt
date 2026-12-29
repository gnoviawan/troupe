package dev.usetroupe.android.feature.settings.agents

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.AgentLogo
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.RowTile
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.settings.ComputerLead
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.SettingsCopy
import dev.usetroupe.android.feature.settings.SettingsListFrame
import dev.usetroupe.android.feature.settings.WatchOnlyCard

/** Where an agent stands on the page. */
enum class AgentPlace { InUse, Available, NotInstalled }

enum class AgentTask(val label: String) {
    SignIn("Sign in"),
    Install("Install"),
}

/**
 * @param says its state in words
 * @param warns the words ask for something
 * @param task the button at the end of its row
 * @param hasAccounts its logins are on Accounts and usage, where a tap leads
 */
@Immutable
data class SettingsAgent(
    val id: String,
    val name: String,
    val logo: AgentLogoSpec? = null,
    val place: AgentPlace = AgentPlace.InUse,
    val says: String? = null,
    val warns: Boolean = false,
    val task: AgentTask? = null,
    val hasAccounts: Boolean = false,
    val about: String = "",
    val version: String = "",
    /** It is ready and this app cannot tell whether it is signed in, so its sheet offers it. */
    val mayNeedSignIn: Boolean = false,
)

sealed interface AgentsList {
    data object Loading : AgentsList

    data object Failed : AgentsList

    @Immutable
    data class Ready(val agents: List<SettingsAgent>) : AgentsList
}

@Immutable
data class AgentsUiState(
    val computer: SettingsComputer? = null,
    val list: AgentsList = AgentsList.Loading,
    /** The agent whose sheet is open. */
    val open: SettingsAgent? = null,
    val signIn: SignInUi? = null,
)

sealed interface AgentsEvent {
    data class Open(val id: String) : AgentsEvent

    data object CloseSheet : AgentsEvent

    data class Install(val id: String) : AgentsEvent

    data class SignIn(val id: String) : AgentsEvent

    data object Retry : AgentsEvent

    data class InSignIn(val event: SignInEvent) : AgentsEvent
}

object AgentsCopy {
    const val TITLE = "Agents"
    const val LEAD = "Programs that do the work."
    const val AVAILABLE = "Available"
    const val NOT_INSTALLED = "Not installed"
    const val FAILED = "The computer did not send its agents."
    const val RETRY = "Try again"

    const val SIGNED_IN = "Signed in"
    const val SIGNED_OUT = "Signed out"
    const val EXPIRED = "Sign in again"
    const val READY = "Ready"
    const val INSTALLING = "Installing…"
    const val NEEDS_NODE = "Needs Node.js on the computer"
    const val NEEDS_UV = "Needs uv on the computer"
    const val NEEDS_RUNTIME = "Needs another program on the computer"
    const val MANUAL = "Install it on the computer itself"
    const val UNAVAILABLE = "Does not run on this computer"
    const val NOT_INSTALLED_NOW = "The computer did not install it. Try again."

    const val STATE = "State"
    const val VERSION = "Version"
    const val CHECK_SIGN_IN = "Troupe cannot see whether {name} is signed in. Sign in if a chat with it asks for it."
}

/** Settings, Agents: the agents of the computer, what each one needs, and the way to give it that. */
@Composable
fun AgentsScreen(
    state: AgentsUiState,
    onBack: () -> Unit,
    onOpenAccounts: () -> Unit,
    onAskForAccess: () -> Unit,
    secrets: SecretActions,
    onEvent: (AgentsEvent) -> Unit,
) {
    val canChange = state.computer?.canChange == true
    Box(Modifier.fillMaxSize()) {
        SettingsListFrame(AgentsCopy.TITLE, onBack) {
            val computer = state.computer ?: return@SettingsListFrame
            item { ComputerLead(computer, AgentsCopy.LEAD) }
            item { WatchOnlyCard(computer.watch, onAskForAccess) }
            when (val list = state.list) {
                AgentsList.Loading -> Unit
                AgentsList.Failed -> {
                    item { RowNote(AgentsCopy.FAILED) }
                    item { SheetRow(AgentsCopy.RETRY, onClick = { onEvent(AgentsEvent.Retry) }) }
                }
                is AgentsList.Ready -> for (place in AgentPlace.entries) {
                    agents(place, list.agents.filter { it.place == place }, canChange, onOpenAccounts, onEvent)
                }
            }
        }
        SheetHost(state.open) { AgentSheet(it, canChange, onEvent) }
        SheetHost(state.signIn) { SignInSheet(it, secrets) { event -> onEvent(AgentsEvent.InSignIn(event)) } }
    }
}

private fun LazyListScope.agents(
    place: AgentPlace,
    agents: List<SettingsAgent>,
    canChange: Boolean,
    onOpenAccounts: () -> Unit,
    onEvent: (AgentsEvent) -> Unit,
) {
    if (agents.isEmpty()) return
    val label = when (place) {
        AgentPlace.InUse -> null
        AgentPlace.Available -> AgentsCopy.AVAILABLE
        AgentPlace.NotInstalled -> AgentsCopy.NOT_INSTALLED
    }
    if (label != null) item(key = label) { SectionLabel(label) }
    items(agents, key = { it.id }) { agent ->
        SheetRow(
            agent.name,
            // An installed agent always says something, a moment after its name is here.
            subtitle = agent.says?.let { stateLine(it, agent.warns) } ?: " ".takeIf { agent.place != AgentPlace.NotInstalled },
            leading = { RowTile { AgentMark(agent.logo, 18.dp) } },
            chevron = agent.task == null,
            end = agent.task?.let { task -> { TaskButton(agent.id, task, canChange, onEvent) } },
            onClick = { if (agent.hasAccounts) onOpenAccounts() else onEvent(AgentsEvent.Open(agent.id)) },
        )
    }
}

/** The state, in amber when it asks for something. The words say it without the colour too. */
@Composable
internal fun stateLine(text: String, warns: Boolean): CharSequence =
    if (!warns) text else buildAnnotatedString { withStyle(SpanStyle(color = TroupeTheme.colors.warning)) { append(text) } }

@Composable
internal fun AgentMark(logo: AgentLogoSpec?, size: Dp) {
    val placeholder = @Composable {
        Icon(TroupeIcons.Bot, contentDescription = null, tint = TroupeTheme.colors.secondaryForeground, modifier = Modifier.size(size))
    }
    if (logo == null) placeholder() else AgentLogo(logo, size, placeholder = placeholder)
}

@Composable
private fun TaskButton(id: String, task: AgentTask, enabled: Boolean, onEvent: (AgentsEvent) -> Unit) = TroupeButton(
    task.label,
    {
        onEvent(
            when (task) {
                AgentTask.SignIn -> AgentsEvent.SignIn(id)
                AgentTask.Install -> AgentsEvent.Install(id)
            },
        )
    },
    size = TroupeButtonSize.PhoneSmall,
    variant = TroupeButtonVariant.Secondary,
    enabled = enabled,
)

@Composable
private fun AgentSheet(agent: SettingsAgent, canChange: Boolean, onEvent: (AgentsEvent) -> Unit) {
    val task = agent.task ?: AgentTask.SignIn.takeIf { agent.mayNeedSignIn }
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(AgentsEvent.CloseSheet) },
        title = agent.name,
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
        footer = task?.let { offered ->
            {
                TroupeButton(
                    offered.label,
                    { onEvent(if (offered == AgentTask.Install) AgentsEvent.Install(agent.id) else AgentsEvent.SignIn(agent.id)) },
                    Modifier.fillMaxWidth(),
                    size = TroupeButtonSize.Phone,
                    enabled = canChange,
                )
            }
        },
    ) {
        if (agent.about.isNotBlank()) RowNote(agent.about)
        agent.says?.let { SheetRow(AgentsCopy.STATE, subtitle = stateLine(it, agent.warns)) }
        if (agent.version.isNotBlank()) SheetRow(AgentsCopy.VERSION, subtitle = agent.version)
        if (agent.mayNeedSignIn) RowNote(SettingsCopy.named(AgentsCopy.CHECK_SIGN_IN, agent.name), Modifier.padding(bottom = 8.dp))
    }
}
