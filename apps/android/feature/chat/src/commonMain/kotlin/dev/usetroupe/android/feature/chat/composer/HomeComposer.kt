package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.sheet.LocalPageScrims

/**
 * Home's composer, the one place a chat starts. While it is open it dims the page over it, which is
 * the page's own ground laid over it in part. Home places it over its tab bar and gives [opening] to the
 * page ([closesComposer]); [LauncherOverlays] go over the whole screen.
 */
@Composable
fun HomeComposer(
    state: LauncherUiState,
    onEvent: (LauncherEvent) -> Unit,
    modifier: Modifier = Modifier,
    editor: ComposerEditor = PlainTextComposerEditor,
    voice: VoiceInput = rememberVoiceInput(state::dictationVocabulary),
    opening: ComposerOpening = rememberComposerOpening(),
    focusRequester: FocusRequester = remember { FocusRequester() },
    placeholder: String = state.placeholder,
) {
    val toLauncher = launcherEvents(onEvent)
    ClosesOnBack(opening)
    Composer(
        state = state.card(placeholder),
        onEvent = { event ->
            if (event == ComposerCardEvent.Submit) opening.close()
            toLauncher(event)
        },
        modifier = modifier.dimsThePage(opening, TroupeTheme.colors.background, LocalPageScrims.current).padding(horizontal = TroupeLayout.RaisedMargin),
        editor = editor,
        voice = voice,
        opening = opening,
        focusRequester = focusRequester,
        band = launchBanner(state, onEvent),
        context = { NewChatContext(state, onEvent) },
    )
}

private fun launchBanner(state: LauncherUiState, onEvent: (LauncherEvent) -> Unit): (@Composable ColumnScope.() -> Unit)? =
    state.banner?.let { banner -> { LauncherBannerView(banner, onEvent) } }

private fun LauncherUiState.card(placeholder: String) = ComposerCardState(
    draft = draft,
    picker = picker,
    assist = assist,
    menu = menu,
    placeholder = if (enabled) placeholder else this.placeholder,
    inputLabel = "Start a task",
    sendMode = sendMode,
    sendLabel = if (sendMode == SendMode.Sending) sendMode.label else "Start chat",
    enabled = enabled,
    // Of "New task in troupe-web" the project is the part that matters.
    shortPlaceholder = projectName.takeIf { enabled && placeholder == this.placeholder },
    stay = stay,
)

/**
 * The card's events for the launcher. Send lets go of the field, so the keyboard leaves with the
 * page and not after it: a field that goes away with its page would hide it only then.
 */
@Composable
private fun launcherEvents(onEvent: (LauncherEvent) -> Unit): (ComposerCardEvent) -> Unit {
    val focus = LocalFocusManager.current
    return { card ->
        val event = card.toLauncher()
        if (event == LauncherEvent.Launch) focus.clearFocus()
        if (event != null) onEvent(event)
    }
}

/** Null for Stop and Steer: no turn runs before the chat starts. */
private fun ComposerCardEvent.toLauncher(): LauncherEvent? = when (this) {
    is ComposerCardEvent.DraftChanged -> LauncherEvent.DraftChanged(draft)
    is ComposerCardEvent.Spoken -> LauncherEvent.Spoken(words, stay)
    ComposerCardEvent.Submit -> LauncherEvent.Launch
    ComposerCardEvent.Stop, ComposerCardEvent.Steer -> null
    ComposerCardEvent.OpenAdd -> LauncherEvent.OpenAddSheet
    is ComposerCardEvent.Assist -> LauncherEvent.Assist(event)
    is ComposerCardEvent.Picker -> LauncherEvent.Picker(event)
}

/** What keeps a chat from starting, across the top of the card, with the one button that helps beside it. */
@Composable
private fun LauncherBannerView(banner: LauncherBanner, onEvent: (LauncherEvent) -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .hairlineBottom(colors.border.copy(alpha = 0.6f), width = 1.dp)
            .padding(horizontal = 20.dp, vertical = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(banner.title, style = TroupeTheme.typography.button, color = if (banner.body == null && banner.action == null) colors.mutedForeground else colors.foreground)
            banner.body?.let {
                Text(it, style = TroupeTheme.typography.row, color = colors.mutedForeground, maxLines = 4, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 2.dp))
            }
        }
        banner.action?.let {
            TroupeButton(it.label, { onEvent(LauncherEvent.BannerActionTapped(it)) }, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.PhoneSmall)
        }
    }
}

/** The sheets: Add, where the chat starts ([PlaceSheets]), and the agent and model sheet. */
@Composable
fun LauncherOverlays(state: LauncherUiState, onEvent: (LauncherEvent) -> Unit) {
    ComposerSheets(
        addOpen = state.sheet == LauncherSheet.Add,
        enabled = state.enabled,
        draft = state.draft,
        assist = state.assist,
        picker = state.picker,
        onClose = { onEvent(LauncherEvent.CloseSheet) },
        onAssist = { onEvent(LauncherEvent.Assist(it)) },
        onPicker = { onEvent(LauncherEvent.Picker(it)) },
    )
    PlaceSheets(state, onEvent)
}
