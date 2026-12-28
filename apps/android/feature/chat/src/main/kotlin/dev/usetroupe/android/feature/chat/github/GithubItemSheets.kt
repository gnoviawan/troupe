package dev.usetroupe.android.feature.chat.github

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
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
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.data.github.GithubGlyph
import dev.usetroupe.android.core.design.RowDivider
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.chat.files.GitText

/** The dots: the page on GitHub, its link, and for an issue its state. */
@Composable
internal fun ItemMenuSheet(state: GithubItemUiState, readOnly: Boolean, onDismiss: () -> Unit, onEvent: (GithubItemEvent) -> Unit) {
    val issue = (state.body as? GithubItemBody.Issue)?.issue
    TroupeMobileSheet(visible = true, onDismissRequest = onDismiss, title = state.title, bodyPadding = PaddingValues(0.dp), bodySpacing = 0.dp) {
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
        if (issue != null) {
            RowDivider()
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

/** Each hand-off with what it does, in words, since hints never show on touch. */
@Composable
internal fun HandOffSheet(handOffs: List<GithubHandOff>, onEvent: (GithubItemEvent) -> Unit) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(GithubItemEvent.HandOffSheet(false)) },
        title = HAND_OFF,
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
    ) {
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

/** The cog's sheet (`g-merge`): the method rows, and the button that repeats it. */
@Composable
internal fun MergeSheet(sheet: GithubMergeSheetUi, readOnly: Boolean, onEvent: (GithubItemEvent) -> Unit) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(GithubItemEvent.MergeSheet(false)) },
        title = sheet.title,
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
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
        sheet.options.forEach { option ->
            key(option.method) {
                SheetRow(
                    title = option.title,
                    subtitle = option.detail,
                    selected = option.selected,
                    enabled = !sheet.busy,
                    onClick = { onEvent(GithubItemEvent.PickMethod(option.method)) },
                )
            }
        }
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
