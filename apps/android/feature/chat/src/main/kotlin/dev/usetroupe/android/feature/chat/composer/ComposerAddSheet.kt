package dev.usetroupe.android.feature.chat.composer

import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/**
 * The `+` sheet, v1 items only (`ComposerAddSheet.tsx`): the Mention and Commands rows, which put
 * `@` or `/` into the draft as plain text and close the sheet. Their subtitles say only that, since
 * this app attaches nothing and lists no commands. The attach tiles, Troupe tools and Connectors are
 * out of v1 and not shown.
 */
@Composable
internal fun ComposerAddSheet(visible: Boolean, enabled: Boolean, onEvent: (ComposerEvent) -> Unit) {
    TroupeMobileSheet(
        visible = visible,
        onDismissRequest = { onEvent(ComposerEvent.CloseSheet) },
        title = "Add to chat",
    ) {
        AddSheetRows(enabled = enabled, onTrigger = { onEvent(ComposerEvent.InsertTrigger(it)) })
    }
}

@Composable
internal fun AddSheetRows(enabled: Boolean, onTrigger: (String) -> Unit) {
    SheetGroup {
        SheetRow(
            title = "Mention a file or conversation",
            subtitle = "Types @ so you can name a file or chat for the agent",
            leading = { IconWellText("@") },
            enabled = enabled,
            onClick = { onTrigger("@") },
        )
        SheetRow(
            title = "Commands",
            subtitle = "Types / so you can start an agent command",
            leading = { IconWellText("/") },
            enabled = enabled,
            onClick = { onTrigger("/") },
        )
    }
}

/** `SheetIconWell` holding a character: 16/24 `muted-foreground` in the 18dp slot. */
@Composable
private fun IconWellText(text: String) {
    Text(text, style = TroupeTheme.typography.field, color = TroupeTheme.colors.mutedForeground)
}
