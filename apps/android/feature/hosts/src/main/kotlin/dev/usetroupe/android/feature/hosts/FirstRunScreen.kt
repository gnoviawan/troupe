package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.keycap

/**
 * First run (`components/onboarding/Onboarding.tsx`): Welcome, then the agents on this computer,
 * then a project folder. The PWA replaces the whole shell; on Android this is the one screen the
 * launcher shows until onboarding completes. Steps are in-screen state only: system back leaves the
 * screen exactly like the PWA's browser back (no history entry per step), and each footer's Back
 * control is the way back.
 */
@Composable
fun FirstRunScreen(state: FirstRunUiState, onEvent: (FirstRunEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val insets = WindowInsets.safeDrawing.asPaddingValues()
    Column(
        Modifier
            .fillMaxSize()
            .background(colors.background)
            .padding(top = insets.calculateTopPadding(), bottom = insets.calculateBottomPadding()),
    ) {
        Column(
            Modifier
                .fillMaxWidth()
                .weight(1f)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 24.dp, vertical = 40.dp),
            verticalArrangement = Arrangement.Center,
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            when (state.step) {
                FirstRunStep.Welcome -> WelcomeStep(state, onEvent)
                FirstRunStep.Agents -> AgentsStep(state, onEvent)
                FirstRunStep.Project -> ProjectStep(state, onEvent)
            }
            if (state.error != null) {
                Spacer(Modifier.height(12.dp))
                FormError(state.error)
            }
        }
        StepFooter(state.step)
    }
}

/** `OnboardingFrame.tsx:55-71`: three 6dp dots (the current one 16dp wide) and `Step n of 3`. */
@Composable
private fun StepFooter(step: FirstRunStep) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            FirstRunStep.entries.forEach { entry ->
                val current = entry == step
                val done = entry.ordinal < step.ordinal
                Box(
                    Modifier
                        .width(if (current) 16.dp else 6.dp)
                        .height(6.dp)
                        .clip(CircleShape)
                        .background(
                            when {
                                current -> colors.foreground
                                done -> colors.foreground.copy(alpha = 0.5f)
                                else -> colors.foreground.copy(alpha = 0.15f)
                            },
                        ),
                )
            }
        }
        Text(
            text = HostsLogic.stepLine(step),
            style = TroupeTheme.typography.numeric,
            color = colors.mutedForeground,
        )
    }
}

/** `WelcomeStep.tsx:48-82`. */
@Composable
private fun WelcomeStep(state: FirstRunUiState, onEvent: (FirstRunEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Column(
        Modifier.widthIn(max = 420.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(32.dp),
    ) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(20.dp)) {
            BrandMark()
            Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    text = HostsCopy.WELCOME_TITLE,
                    style = type.hero,
                    color = colors.foreground,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.semantics { heading() },
                )
                Text(
                    text = HostsCopy.WELCOME_BODY,
                    style = type.body,
                    color = colors.mutedForeground,
                    textAlign = TextAlign.Center,
                )
            }
        }

        Column(
            Modifier
                .fillMaxWidth()
                .clip(TroupeRadii.LgShape)
                .border(TroupeHairline.Regular, colors.border, TroupeRadii.LgShape)
                .background(colors.card),
        ) {
            listOf(HostsCopy.WELCOME_STEP_1, HostsCopy.WELCOME_STEP_2, HostsCopy.WELCOME_STEP_3)
                .forEachIndexed { index, line ->
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .then(if (index == 0) Modifier else Modifier.hairlineTop(colors.border))
                            .heightIn(min = 40.dp)
                            .padding(horizontal = 12.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Box(
                            Modifier.size(20.dp).clip(CircleShape).background(colors.muted),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                text = (index + 1).toString(),
                                style = type.caption.copy(fontSize = 12.sp, lineHeight = 12.sp, fontWeight = FontWeight.Medium),
                                color = colors.mutedForeground,
                            )
                        }
                        Text(line, style = type.body, color = colors.foreground)
                    }
                }
        }

        Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(HostsCopy.APPEARANCE, style = type.body, color = colors.mutedForeground, modifier = Modifier.weight(1f))
                AppearanceTrack(dark = state.dark, onChange = { onEvent(FirstRunEvent.SetAppearance(it)) })
            }
            GateButton(
                text = HostsCopy.GET_STARTED,
                onClick = { onEvent(FirstRunEvent.Start) },
                enabled = !state.busy,
            )
        }
    }
}

/** `WelcomeStep.tsx:25-39`: a 48dp track, 44dp segments, the active one a neutral keycap. */
@Composable
private fun AppearanceTrack(dark: Boolean, onChange: (Boolean) -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .clip(TroupeRadii.LgShape)
            .border(TroupeHairline.Regular, colors.border, TroupeRadii.LgShape)
            .background(colors.card)
            .padding(2.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        AppearanceSegment(HostsCopy.APPEARANCE_DARK, dark, { onChange(true) })
        AppearanceSegment(HostsCopy.APPEARANCE_LIGHT, !dark, { onChange(false) })
    }
}

@Composable
private fun AppearanceSegment(label: String, active: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .height(44.dp)
            .clip(TroupeRadii.MdShape)
            .then(if (active) Modifier.keycap(TroupeRadii.MdShape) else Modifier)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 12.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium),
            color = if (active) colors.foreground else colors.mutedForeground,
        )
    }
}

/** `AgentsStep.tsx`: the found line, the list of agents and the choice. */
@Composable
private fun AgentsStep(state: FirstRunUiState, onEvent: (FirstRunEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Column(Modifier.widthIn(max = 560.dp), verticalArrangement = Arrangement.spacedBy(24.dp)) {
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                text = HostsCopy.AGENTS_TITLE,
                style = type.dialogTitle.copy(lineHeight = 28.sp),
                color = colors.foreground,
                modifier = Modifier.semantics { heading() },
            )
            Text(HostsCopy.AGENTS_BODY, style = type.body, color = colors.mutedForeground)
        }

        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(state.agentsFoundLabel, style = type.caption, color = colors.mutedForeground, modifier = Modifier.weight(1f))
            TroupeButton(
                text = HostsCopy.AGENTS_CHECK_AGAIN,
                onClick = { onEvent(FirstRunEvent.CheckAgain) },
                variant = TroupeButtonVariant.Ghost,
                size = TroupeButtonSize.Sm,
                enabled = !state.agentsLoading,
                leadingIcon = TroupeIcons.RefreshCw,
            )
        }

        if (state.agentsLoading) {
            Row(
                Modifier
                    .fillMaxWidth()
                    .clip(TroupeRadii.LgShape)
                    .border(TroupeHairline.Regular, colors.border, TroupeRadii.LgShape)
                    .background(colors.card)
                    .heightIn(min = 56.dp)
                    .padding(horizontal = 12.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(HostsCopy.AGENTS_LOADING_ROW, style = type.caption, color = colors.mutedForeground, modifier = Modifier.weight(1f))
                StatusWord(HostsCopy.AGENTS_CHECKING, HostLamp.Spinner)
            }
        } else {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                state.agents.forEach { agent ->
                    AgentOptionRow(
                        agent = agent,
                        chosen = state.chosenAgentId == agent.id,
                        onClick = { onEvent(FirstRunEvent.ChooseAgent(agent.id)) },
                        onAction = { onEvent(FirstRunEvent.InstallAgent(agent.id)) },
                    )
                }
            }
            if (state.agents.none { it.status == AgentStatus.Ready }) {
                Text(HostsCopy.AGENTS_NONE_READY, style = type.caption, color = colors.mutedForeground)
            }
        }

        OnboardingFooter(
            back = { onEvent(FirstRunEvent.Back) },
            actions = {
                val chosen = state.agents.firstOrNull { it.id == state.chosenAgentId }
                TroupeButton(
                    text = if (chosen != null) {
                        HostsCopy.fill(HostsCopy.AGENTS_CONTINUE_WITH, mapOf("agent" to chosen.name))
                    } else {
                        HostsCopy.AGENTS_CONTINUE
                    },
                    onClick = { onEvent(FirstRunEvent.Continue) },
                    modifier = Modifier.fillMaxWidth(),
                    variant = TroupeButtonVariant.Primary,
                    size = TroupeButtonSize.Touch,
                    enabled = chosen != null && !state.busy,
                )
            },
            secondaryAction = {
                TroupeButton(
                    text = HostsCopy.AGENTS_SET_UP_LATER,
                    onClick = { onEvent(FirstRunEvent.SetUpLater) },
                    variant = TroupeButtonVariant.Ghost,
                    size = TroupeButtonSize.Sm,
                )
            },
        )
    }
}

/** `AgentSetupRow.tsx:241-274`: a ready row is tappable; status and action sit under the name. */
@Composable
private fun AgentOptionRow(
    agent: FirstRunAgentUi,
    chosen: Boolean,
    onClick: () -> Unit,
    onAction: () -> Unit,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val ready = agent.status == AgentStatus.Ready
    Column(
        Modifier
            .fillMaxWidth()
            .clip(TroupeRadii.LgShape)
            .background(if (chosen) colors.foreground.copy(alpha = 0.03f) else colors.card)
            .border(
                TroupeHairline.Regular,
                if (chosen) colors.foreground.copy(alpha = 0.12f) else colors.border,
                TroupeRadii.LgShape,
            )
            .then(if (ready) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)
            .alpha(if (ready || chosen) 1f else 0.75f)
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Box(Modifier.size(32.dp).clip(TroupeRadii.LgShape).background(colors.muted), contentAlignment = Alignment.Center) {
                Icon(TroupeIcons.Bot, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(16.dp))
            }
            Column(Modifier.weight(1f)) {
                Text(
                    text = agent.name,
                    style = type.sheetRowTitle.copy(fontWeight = FontWeight.Medium),
                    color = colors.foreground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = agent.detail,
                    style = type.sheetRowSubtitle,
                    color = colors.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Spacer(Modifier.weight(1f))
            StatusWord(
                text = HostsLogic.agentStatusWord(agent.status),
                lamp = agentLamp(agent.status),
                warning = agentNeedsAttention(agent.status),
            )
            if (agent.actionLabel != null) {
                TroupeButton(
                    text = if (agent.busy) HostsCopy.AGENT_INSTALLING else agent.actionLabel,
                    onClick = onAction,
                    variant = TroupeButtonVariant.Secondary,
                    size = TroupeButtonSize.Touch,
                    enabled = !agent.busy,
                )
            }
            if (chosen) {
                Icon(TroupeIcons.Check, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(14.dp))
            } else {
                Spacer(Modifier.size(14.dp))
            }
        }
    }
}

/** `StatusWord` tones for the agent list: green when ready, warning when the row needs the user. */
private fun agentLamp(status: AgentStatus): HostLamp = when (status) {
    AgentStatus.Ready -> HostLamp.Success
    AgentStatus.Checking -> HostLamp.Spinner
    AgentStatus.NeedsSignIn, AgentStatus.NeedsUv, AgentStatus.NeedsNode -> HostLamp.Warning
    AgentStatus.NotInstalled, AgentStatus.NotAvailable -> HostLamp.Muted
}

private fun agentNeedsAttention(status: AgentStatus): Boolean = when (status) {
    AgentStatus.NeedsSignIn, AgentStatus.NeedsUv, AgentStatus.NeedsNode -> true
    else -> false
}

/** `ProjectStep.tsx:113-144`: choose a folder, or create one, then Continue. */
@Composable
private fun ProjectStep(state: FirstRunUiState, onEvent: (FirstRunEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Column(Modifier.widthIn(max = 480.dp), verticalArrangement = Arrangement.spacedBy(24.dp)) {
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                text = HostsCopy.PROJECT_TITLE,
                style = type.dialogTitle.copy(lineHeight = 28.sp),
                color = colors.foreground,
                modifier = Modifier.semantics { heading() },
            )
            Text(HostsCopy.PROJECT_BODY, style = type.body, color = colors.mutedForeground)
        }

        if (state.project != null) {
            SettingsCard {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Icon(TroupeIcons.Folder, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
                    Column(Modifier.weight(1f)) {
                        Text(state.project.name, style = type.sheetRowTitle.copy(fontWeight = FontWeight.Medium), color = colors.foreground)
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            Text(
                                text = state.project.path,
                                style = type.code.copy(lineHeight = 18.sp),
                                color = colors.mutedForeground,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f, fill = false),
                            )
                            if (state.project.branch != null) {
                                Icon(TroupeIcons.GitBranch, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(12.dp))
                                Text(state.project.branch, style = type.caption, color = colors.mutedForeground, maxLines = 1)
                            }
                        }
                    }
                    TroupeButton(
                        text = HostsCopy.PROJECT_CHANGE,
                        onClick = { onEvent(FirstRunEvent.ChangeProject) },
                        variant = TroupeButtonVariant.Ghost,
                        size = TroupeButtonSize.Sm,
                    )
                }
            }
        } else {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                ProjectChoice(
                    icon = if (state.projectOpening) TroupeIcons.Loader2 else TroupeIcons.FolderOpen,
                    title = HostsCopy.PROJECT_OPEN_FOLDER,
                    subtitle = HostsCopy.PROJECT_OPEN_SUBTITLE,
                    enabled = !state.projectOpening,
                    onClick = { onEvent(FirstRunEvent.OpenFolder) },
                )
                ProjectChoice(
                    icon = TroupeIcons.FolderPlus,
                    title = HostsCopy.PROJECT_CREATE,
                    subtitle = HostsCopy.PROJECT_CREATE_SUBTITLE,
                    enabled = !state.projectOpening,
                    onClick = { onEvent(FirstRunEvent.CreateProject) },
                )
            }
        }

        OnboardingFooter(
            back = { onEvent(FirstRunEvent.Back) },
            actions = {
                TroupeButton(
                    text = HostsCopy.CONTINUE,
                    onClick = { onEvent(FirstRunEvent.Continue) },
                    variant = TroupeButtonVariant.Primary,
                    size = TroupeButtonSize.Sm,
                    enabled = state.project != null && !state.busy,
                )
            },
            secondaryAction = {
                TroupeButton(
                    text = HostsCopy.PROJECT_SKIP,
                    onClick = { onEvent(FirstRunEvent.SkipProject) },
                    variant = TroupeButtonVariant.Ghost,
                    size = TroupeButtonSize.Sm,
                )
            },
        )
    }
}

@Composable
private fun ProjectChoice(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    title: String,
    subtitle: String,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .alpha(if (enabled) 1f else 0.6f)
            .clip(TroupeRadii.LgShape)
            .background(colors.card)
            .border(TroupeHairline.Regular, colors.border, TroupeRadii.LgShape)
            .then(if (enabled) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)
            .padding(12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(Modifier.size(32.dp).clip(TroupeRadii.LgShape).background(colors.muted), contentAlignment = Alignment.Center) {
            Icon(icon, contentDescription = null, tint = colors.foreground.copy(alpha = 0.8f), modifier = Modifier.size(16.dp))
        }
        Column(Modifier.weight(1f)) {
            Text(title, style = TroupeTheme.typography.sheetRowTitle.copy(fontWeight = FontWeight.Medium), color = colors.foreground)
            Text(subtitle, style = TroupeTheme.typography.sheetRowSubtitle, color = colors.mutedForeground)
        }
    }
}

/**
 * `OnboardingFrame.tsx:108`: Back on the left with the quiet action, then the step's primary action
 * under it at full width. The PWA lets the footer wrap; on a 364dp phone at the 15px floor the
 * `Continue with {agent}` label no longer fits beside Back, so the primary action gets its own row.
 */
@Composable
private fun OnboardingFooter(
    back: () -> Unit,
    actions: @Composable () -> Unit,
    secondaryAction: (@Composable () -> Unit)? = null,
) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            TroupeButton(
                text = HostsCopy.BACK_LABEL,
                onClick = back,
                variant = TroupeButtonVariant.Ghost,
                size = TroupeButtonSize.Sm,
                leadingIcon = TroupeIcons.ArrowLeft,
            )
            Spacer(Modifier.weight(1f))
            secondaryAction?.invoke()
        }
        actions()
    }
}

/** A stand-in for the PWA's custom `TermulMark`; a real brand mark is a follow-up. */
@Composable
private fun BrandMark() {
    val colors = TroupeTheme.colors
    Box(
        Modifier.size(56.dp).clip(TroupeRadii.XlShape).background(colors.muted),
        contentAlignment = Alignment.Center,
    ) {
        Icon(TroupeIcons.MessageSquare, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(28.dp))
    }
}

/** The boot loading state (`WorkspaceLoadingScreen.tsx:12-15`): the canvas and `Loading...`. */
@Composable
fun BootLoadingScreen(modifier: Modifier = Modifier) {
    Box(modifier.fillMaxSize().background(TroupeTheme.colors.background), contentAlignment = Alignment.Center) {
        Text(
            text = HostsCopy.LOADING,
            style = TroupeTheme.typography.body,
            color = TroupeTheme.colors.mutedForeground,
        )
    }
}
