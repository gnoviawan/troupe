package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.WordsField
import dev.usetroupe.android.core.design.mirrorInRtl

/** The header has room for its two lines, also while there is only one to show. */
@Composable
internal fun headerHeight(): Dp = with(LocalDensity.current) { 24.sp.toDp() + 18.sp.toDp() + 10.dp }.coerceAtLeast(52.dp)

/** Over the list: whose it is, what a page is called, or the search field. It is as high in every case. */
@Composable
internal fun ModelSheetHeader(picker: ModelPickerState, recent: Boolean, searching: Boolean, onEvent: (ModelPickerEvent) -> Unit, onSearch: (Boolean) -> Unit) {
    val page = picker.path.lastOrNull()
    Row(
        Modifier.fillMaxWidth().height(headerHeight()).testTag("picker-header").padding(start = if (page == null) 12.dp else 0.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        when {
            page != null -> {
                HeaderAction(TroupeIcons.ArrowLeft, "Back", { onEvent(ModelPickerEvent.Back) }, Modifier.mirrorInRtl())
                Title(pageTitle(picker, page), Modifier.weight(1f))
            }
            searching -> SearchField(picker, onEvent, onClose = { onSearch(false) })
            recent -> Title(RECENT, Modifier.weight(1f))
            else -> {
                AgentTitle(picker, onAccounts = { onEvent(ModelPickerEvent.OpenAccounts) }, Modifier.weight(1f))
                if (picker.searchable) {
                    TroupeIconButton(TroupeIcons.Search, contentDescription = "Search models", onClick = { onSearch(true) }, iconSize = 21.dp, modifier = Modifier.testTag("picker-find"))
                }
            }
        }
    }
}

private fun pageTitle(picker: ModelPickerState, page: ModelSheetRoute): String = when (page) {
    ModelSheetRoute.MoreAgents -> MORE_AGENTS
    is ModelSheetRoute.Option -> picker.choice(page.optionId)?.label ?: "Options"
    else -> picker.model?.drawn ?: picker.agentName
}

@Composable
private fun Title(text: String, modifier: Modifier) = Text(
    text,
    style = TroupeTheme.typography.sheetHeading,
    color = TroupeTheme.colors.foreground,
    maxLines = 1,
    overflow = TextOverflow.Ellipsis,
    modifier = modifier.semantics { heading() },
)

/** The agent, and what is left of its account; a tap on that goes to the accounts. */
@Composable
private fun AgentTitle(picker: ModelPickerState, onAccounts: () -> Unit, modifier: Modifier) {
    val armed = picker.agents.firstOrNull { it.id == picker.armedId }
    val account = picker.account.takeIf { armed == null }
    val touch = if (account == null) Modifier else Modifier.testTag("picker-account").clickable(interactionSource = null, indication = null, onClickLabel = "Open accounts", role = Role.Button, onClick = onAccounts)
    Column(modifier.fillMaxHeight().then(touch), verticalArrangement = Arrangement.Center) {
        Title(armed?.name ?: picker.agentName, Modifier)
        if (account != null) {
            BoxWithConstraints {
                val measurer = rememberTextMeasurer()
                val style = TroupeTheme.typography.meta
                val ways = accountWords(account.words)
                val words = ways.firstOrNull { measurer.measure(it, style, softWrap = false, maxLines = 1).size.width <= constraints.maxWidth } ?: ways.last()
                Text(
                    if (account.near) words.warned(usedPart(words)) else AnnotatedString(words),
                    style = style,
                    color = TroupeTheme.colors.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.semantics { contentDescription = "${account.name}. ${account.words}" },
                )
            }
        }
    }
}

/** "96% used" of "Opus weekly limit, 96% used, resets tomorrow 02:10". */
private fun usedPart(words: String): String = Regex("\\d+%( used)?").find(words)?.value ?: words

/** The words for less and less room: without the name of the limit, then without "used". How much and until when stay. */
internal fun accountWords(words: String): List<String> {
    val used = Regex("\\d+% used").find(words) ?: return listOf(words)
    val short = words.drop(used.range.first)
    return listOf(words, short, short.replaceFirst("% used", "%"))
}

@Composable
private fun SearchField(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit, onClose: () -> Unit) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.field.copy(color = colors.foreground)
    val focus = remember { FocusRequester() }
    val focusManager = LocalFocusManager.current
    val words = "Search ${picker.agentName} models"
    LaunchedEffect(Unit) { focus.requestFocus() }
    Row(
        Modifier.fillMaxWidth().height(maxOf(44.dp, headerHeight() - 8.dp)).background(colors.muted, TroupeRadii.ButtonShape).padding(start = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.Search, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp))
        WordsField(
            value = picker.query,
            onValueChange = { onEvent(ModelPickerEvent.QueryChanged(it)) },
            singleLine = true,
            textStyle = style,
            cursorBrush = SolidColor(colors.foreground),
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { focusManager.clearFocus() }),
            modifier = Modifier.weight(1f).focusRequester(focus).testTag("picker-search").semantics { contentDescription = words },
            decorationBox = { inner ->
                Box(contentAlignment = Alignment.CenterStart) {
                    if (picker.query.isEmpty()) Text(words, style = style, color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    inner()
                }
            },
        )
        TroupeIconButton(TroupeIcons.X, contentDescription = "Close search", onClick = onClose, iconSize = 18.dp, tint = colors.mutedForeground)
    }
}
