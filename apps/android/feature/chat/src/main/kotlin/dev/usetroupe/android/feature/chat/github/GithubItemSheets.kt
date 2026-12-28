package dev.usetroupe.android.feature.chat.github

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.data.github.GithubGlyph
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.keycap
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.chat.files.GitText
import dev.usetroupe.android.feature.chat.work.pressFill

/** The dots: the page on GitHub, its link, and for an issue its state. */
@Composable
internal fun ItemMenuSheet(state: GithubItemUiState, readOnly: Boolean, onDismiss: () -> Unit, onEvent: (GithubItemEvent) -> Unit) {
    val issue = (state.body as? GithubItemBody.Issue)?.issue
    TroupeMobileSheet(visible = true, onDismissRequest = onDismiss, title = state.title, bodySpacing = 10.dp) {
        SheetGroup {
            SheetRow(
                title = "Open on GitHub",
                icon = TroupeIcons.ExternalLink,
                onClick = {
                    onDismiss()
                    onEvent(GithubItemEvent.OpenOnGithub)
                },
            )
            SheetRow(
                title = "Copy link",
                icon = TroupeIcons.Link2,
                onClick = {
                    onDismiss()
                    onEvent(GithubItemEvent.CopyLink)
                },
            )
        }
        if (issue != null) {
            SheetGroup {
                val open = issue.header.pill.glyph == GithubGlyph.IssueOpen
                SheetRow(
                    title = issue.stateAction,
                    icon = if (open) TroupeIcons.CircleCheck else TroupeIcons.RotateCcw,
                    enabled = !readOnly && !issue.stateBusy,
                    reason = state.blocked,
                    onClick = {
                        onDismiss()
                        onEvent(GithubItemEvent.ToggleState)
                    },
                )
                if (open) {
                    SheetRow(
                        title = "Close as not planned",
                        icon = TroupeIcons.CircleMinus,
                        enabled = !readOnly && !issue.stateBusy,
                        onClick = {
                            onDismiss()
                            onEvent(GithubItemEvent.CloseNotPlanned)
                        },
                    )
                }
            }
        }
    }
}

/** Each hand-off with what it does, in words, since hints never show on touch. */
@Composable
internal fun HandOffSheet(handOffs: List<GithubHandOff>, onEvent: (GithubItemEvent) -> Unit) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(GithubItemEvent.HandOffSheet(false)) },
        title = HAND_OFF,
        bodySpacing = 10.dp,
    ) {
        SheetGroup {
            handOffs.forEach { handOff ->
                key(handOff) {
                    SheetRow(
                        title = handOff.title,
                        subtitle = handOff.hint,
                        icon = TroupeIcons.Bot,
                        onClick = { onEvent(GithubItemEvent.HandOff(handOff)) },
                    )
                }
            }
        }
    }
}

/** The cog's sheet (`g-merge`): the method rows, the picked one on the keycap, and the button that repeats it. */
@Composable
internal fun MergeSheet(sheet: GithubMergeSheetUi, readOnly: Boolean, onEvent: (GithubItemEvent) -> Unit) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(GithubItemEvent.MergeSheet(false)) },
        title = sheet.title,
        bodySpacing = 2.dp,
        footer = {
            BusyButton(
                label = sheet.button,
                icon = TroupeIcons.GitMerge,
                busy = sheet.busy,
                enabled = sheet.enabled && !sheet.busy && !readOnly,
                variant = TroupeButtonVariant.Primary,
                onClick = { onEvent(GithubItemEvent.Merge) },
                modifier = Modifier.fillMaxWidth(),
            )
        },
    ) {
        Column(Modifier.fillMaxWidth().selectableGroup(), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            sheet.options.forEach { option ->
                key(option.method) {
                    MethodRow(option = option, enabled = !sheet.busy, onClick = { onEvent(GithubItemEvent.PickMethod(option.method)) })
                }
            }
        }
    }
}

/** `.g-mo`: the method and what it does to the branch. Picked wears the keycap, never a tick. */
@Composable
private fun MethodRow(option: GithubMergeOptionUi, enabled: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(13.dp)
    val interaction = remember { MutableInteractionSource() }
    Column(
        Modifier
            .fillMaxWidth()
            .then(
                if (option.selected) {
                    Modifier.keycap(shape).border(TroupeHairline.Thin, colors.popoverEdge, shape)
                } else {
                    Modifier.background(pressFill(interaction), shape)
                },
            )
            .selectable(
                selected = option.selected,
                interactionSource = interaction,
                indication = null,
                enabled = enabled,
                role = Role.RadioButton,
                onClick = onClick,
            )
            .heightIn(min = 58.dp)
            .padding(horizontal = 14.dp, vertical = 6.dp),
        verticalArrangement = Arrangement.Center,
    ) {
        Text(text = option.title, style = GitText.rowTitle, color = colors.foreground)
        Text(text = option.detail, style = GitText.meta, color = colors.mutedForeground)
    }
}

/** A comment: several lines, the error in words, and Send, which stays on the screen over the keyboard. */
@Composable
internal fun ComposerSheet(composer: GithubComposerUi, readOnly: Boolean, onEvent: (GithubItemEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(12.dp)
    val style = GithubItemText.field.copy(color = colors.foreground)
    val focus = remember { FocusRequester() }
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(GithubItemEvent.Composer(false)) },
        title = "Comment",
        bodySpacing = 10.dp,
        footer = {
            BusyButton(
                label = if (composer.sending) "Sending…" else "Send",
                icon = TroupeIcons.ArrowUp,
                busy = composer.sending,
                enabled = composer.draft.isNotBlank() && !composer.sending && !readOnly,
                variant = TroupeButtonVariant.Primary,
                onClick = { onEvent(GithubItemEvent.SendComment) },
                modifier = Modifier.fillMaxWidth(),
            )
        },
    ) {
        BasicTextField(
            value = composer.draft,
            onValueChange = { onEvent(GithubItemEvent.Draft(it)) },
            enabled = !composer.sending && !readOnly,
            textStyle = style,
            cursorBrush = SolidColor(colors.foreground),
            minLines = 3,
            maxLines = 10,
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
            modifier = Modifier
                .fillMaxWidth()
                .focusRequester(focus)
                .semantics { contentDescription = "Comment" },
            decorationBox = { inner ->
                Box(
                    Modifier
                        .fillMaxWidth()
                        .background(colors.controlFill, shape)
                        .border(TroupeHairline.Regular, colors.popoverEdge, shape)
                        .padding(horizontal = 14.dp, vertical = 11.dp),
                ) {
                    if (composer.draft.isEmpty()) {
                        Text(text = "Leave a comment", style = style, color = colors.mutedForeground)
                    }
                    inner()
                }
            },
        )
        LaunchedEffect(Unit) { focus.requestFocus() }
        composer.error?.let { error ->
            Text(
                text = error,
                style = GitText.meta,
                color = colors.destructive,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 4.dp).semantics { liveRegion = LiveRegionMode.Assertive },
            )
        }
    }
}
