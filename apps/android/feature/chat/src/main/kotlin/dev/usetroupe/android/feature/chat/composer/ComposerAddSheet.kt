package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.data.composer.SlashItem
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/**
 * "Add to chat" (mockup `c-attach`): Photo, Camera and File open the system pickers; "Mention a
 * file" puts an `@` in the draft so the `@` menu opens; the Commands list with its own search puts
 * `/name` first in the draft. Agent skills sit in the same list as "Skill · …". Mentioning another
 * chat is not built on the phone, so the row names files only.
 */
@Composable
internal fun AddToChatSheet(
    visible: Boolean,
    enabled: Boolean,
    assist: ComposerAssist,
    onDismiss: () -> Unit,
    onPick: (AttachSource) -> Unit,
    onAssist: (AssistEvent) -> Unit,
) {
    TroupeMobileSheet(
        visible = visible,
        onDismissRequest = onDismiss,
        title = "Add to chat",
        bodyPadding = PaddingValues(top = 4.dp, bottom = 8.dp),
        bodySpacing = 0.dp,
    ) {
        AttachTiles(enabled = enabled, onPick = onPick)
        MentionRow(assist, enabled = enabled, onClick = { onAssist(AssistEvent.StartMention) })
        Box(Modifier.padding(horizontal = 20.dp, vertical = 6.dp).fillMaxWidth().height(TroupeHairline.Thin).background(TroupeTheme.colors.border))
        Text(
            "Commands",
            style = TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp, fontWeight = FontWeight.Medium),
            color = TroupeTheme.colors.mutedForeground,
            modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 8.dp, bottom = 6.dp).semantics { heading() },
        )
        CommandSearchField(assist.local.sheetQuery, onChange = { onAssist(AssistEvent.SheetQuery(it)) })
        val items = assist.sheetItems
        if (items.isEmpty()) {
            MenuNote(slashEmptyText(assist, assist.local.sheetQuery), Modifier.padding(horizontal = 20.dp, vertical = 14.dp))
        } else {
            items.forEach { item ->
                key(item.key) {
                    SlashRow(item, enabled = enabled, onClick = { onAssist(AssistEvent.PickSlash(item)) })
                }
            }
        }
    }
}

/** What an empty Commands list says. */
internal fun slashEmptyText(assist: ComposerAssist, filter: String): String = when {
    filter.isNotBlank() -> "No commands or skills match “$filter”"
    assist.beforeSession -> "No skills on this computer. The agent's commands show once the chat starts."
    else -> "This agent has not listed any commands yet."
}

internal val SlashItem.key: String get() = when (this) {
    is SlashItem.Command -> "command:$name"
    is SlashItem.Skill -> "skill:$name"
}

/** The row's second column: skills read "Skill · …" (mockup `c-attach`). */
internal val SlashItem.detail: String get() = when (this) {
    is SlashItem.Command -> description
    is SlashItem.Skill -> if (description.isBlank()) "Skill" else "Skill · $description"
}

private val TileShape = RoundedCornerShape(16.dp)

/** `.c-tiles`: three 78dp tiles, 8dp apart, 16dp from the sides. */
@Composable
private fun AttachTiles(enabled: Boolean, onPick: (AttachSource) -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 2.dp, bottom = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        AttachSource.entries.forEach { source ->
            AttachTile(source, enabled = enabled, onClick = { onPick(source) }, modifier = Modifier.weight(1f))
        }
    }
}

private val AttachSource.icon: ImageVector get() = when (this) {
    AttachSource.Photo -> TroupeIcons.ImageIcon
    AttachSource.Camera -> TroupeIcons.Camera
    AttachSource.File -> TroupeIcons.File
}

/** `.c-tile`: `muted` fill, a hairline edge, the 22dp glyph over a 13/medium label. */
@Composable
private fun AttachTile(source: AttachSource, enabled: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Column(
        modifier
            .height(78.dp)
            .clip(TileShape)
            .background(colors.muted)
            .border(TroupeHairline.Thin, colors.border, TileShape)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .alpha(if (enabled) 1f else 0.5f)
            .semantics { contentDescription = "Attach ${source.label.lowercase()}" }
            .testTag("attach-${source.name.lowercase()}"),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(7.dp, Alignment.CenterVertically),
    ) {
        Icon(source.icon, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(22.dp))
        Text(source.label, style = TroupeTheme.typography.row.copy(fontSize = 13.sp, fontWeight = FontWeight.Medium), color = colors.foreground)
    }
}

/** `.c-mrow`: the at-sign, "Mention a file" over where from, and a chevron. */
@Composable
private fun MentionRow(assist: ComposerAssist, enabled: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val on = enabled && assist.canMention
    val subtitle = when {
        !assist.canMention -> "This chat has no project folder to search"
        assist.projectName != null -> "A file from ${assist.projectName}"
        else -> "A file from this project"
    }
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .clickable(enabled = on, role = Role.Button, onClick = onClick)
            .alpha(if (on) 1f else 0.5f)
            .padding(horizontal = 20.dp)
            .testTag("attach-mention"),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.AtSign, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(20.dp))
        Column(Modifier.weight(1f)) {
            Text("Mention a file", style = TroupeTheme.typography.row.copy(fontSize = 15.sp), color = colors.foreground)
            Text(subtitle, style = TroupeTheme.typography.caption.copy(fontSize = 12.sp, lineHeight = 16.sp), color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
    }
}

/** `.c-srch`: a 40dp `muted` well, 12dp radius, the 16dp glyph and 14dp text. */
@Composable
private fun CommandSearchField(value: String, onChange: (String) -> Unit) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.row.copy(fontSize = 14.sp, color = colors.foreground)
    Row(
        Modifier
            .padding(start = 16.dp, end = 16.dp, top = 2.dp, bottom = 4.dp)
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .padding(vertical = 4.dp)
            .background(colors.muted, RoundedCornerShape(12.dp))
            .padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.Search, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
        BasicTextField(
            value = value,
            onValueChange = onChange,
            singleLine = true,
            textStyle = style,
            cursorBrush = SolidColor(colors.foreground),
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                imeAction = ImeAction.Search,
            ),
            modifier = Modifier.weight(1f).semantics { contentDescription = "Search commands and skills" }.testTag("attach-command-search"),
            decorationBox = { inner ->
                Box(Modifier.heightIn(min = 40.dp), contentAlignment = Alignment.CenterStart) {
                    if (value.isEmpty()) Text("Search commands and skills", style = style, color = colors.mutedForeground, maxLines = 1)
                    inner()
                }
            },
        )
    }
}

/**
 * `.c-cmd`: `/name` in mono (at least 92dp wide) and the description, one line each. The row
 * reads "/review, Review the changes so far" to TalkBack. [inset] lines it up with its list's heading.
 */
@Composable
internal fun SlashRow(item: SlashItem, enabled: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier, inset: Dp = 20.dp) {
    val colors = TroupeTheme.colors
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 50.dp)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { contentDescription = "/${item.name}, ${item.detail}" }
            .padding(horizontal = inset),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            "/${item.name}",
            style = TroupeTheme.typography.code.copy(fontSize = 14.sp),
            color = colors.foreground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.widthIn(min = 92.dp, max = 180.dp),
        )
        Text(
            item.detail,
            style = TroupeTheme.typography.row.copy(fontSize = 13.sp),
            color = colors.mutedForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
    }
}

/** A muted one-line note in a menu: empty, loading or failed. */
@Composable
internal fun MenuNote(text: String, modifier: Modifier = Modifier, leading: @Composable (() -> Unit)? = null) {
    Row(modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        leading?.invoke()
        Text(text, style = TroupeTheme.typography.row.copy(fontSize = 14.sp), color = TroupeTheme.colors.mutedForeground)
    }
}
