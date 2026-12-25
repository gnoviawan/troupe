package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.data.composer.SlashItem
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/**
 * "Add to chat" (chat v2 A4). Top to bottom: the phone's recent photos (a tap attaches one, again
 * takes it out, and the sheet stays open for more), the Photos, Camera, File and Repo file tiles
 * (Repo file puts an `@` in the draft so the `@` menu opens), then the Context group, whose
 * "Skills and commands" row pushes the searchable list that puts `/name` first in the draft.
 * [attached] holds the draft's attachment ids, so recent photos already in it show as picked.
 */
@Composable
internal fun AddToChatSheet(
    visible: Boolean,
    enabled: Boolean,
    assist: ComposerAssist,
    attached: Set<String>,
    onDismiss: () -> Unit,
    onPick: (AttachSource) -> Unit,
    onAssist: (AssistEvent) -> Unit,
    recent: RecentPhotoSource = rememberRecentPhotos(visible, onAssist),
) {
    var path by remember { mutableStateOf(emptyList<String>()) }
    LaunchedEffect(visible) { if (!visible) path = emptyList() }
    TroupeMobileSheet(
        visible = visible,
        onDismissRequest = onDismiss,
        title = if (path.isEmpty()) "Add to chat" else "Skills and commands",
        path = path,
        onBack = { path = emptyList() },
        bodyPadding = PaddingValues(top = 4.dp, bottom = 8.dp),
        bodySpacing = 0.dp,
    ) { route ->
        if (route == SKILLS_ROUTE) {
            SkillsAndCommands(assist, enabled = enabled, onAssist = onAssist)
        } else {
            RecentPhotoRow(recent, attached = attached, enabled = enabled)
            SectionLabel("Add")
            AddTiles(enabled = enabled, canMention = assist.canMention || assist.canPickProject, onPick = onPick, onMention = { onAssist(AssistEvent.StartMention) })
            SectionLabel("Context")
            Box(Modifier.padding(horizontal = 16.dp)) {
                SheetGroup {
                    SheetRow(
                        title = "Skills and commands",
                        icon = TroupeIcons.Sparkles,
                        value = skillsValue(assist),
                        chevron = true,
                        enabled = enabled,
                        onClick = { path = listOf(SKILLS_ROUTE) },
                        modifier = Modifier.testTag("attach-skills"),
                    )
                }
            }
        }
    }
}

private const val SKILLS_ROUTE = "skills"

/** The Context row's value: how many skills, or nothing when there are none or they failed to load. */
private fun skillsValue(assist: ComposerAssist): String? = when {
    assist.skillsFailure == AssistFailure.Failed -> "Couldn't load"
    assist.skills.isEmpty() -> null
    assist.skills.size == 1 -> "1 skill"
    else -> "${assist.skills.size} skills"
}

@Composable
private fun SectionLabel(text: String) {
    Text(
        text,
        style = TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp, fontWeight = FontWeight.Medium),
        color = TroupeTheme.colors.mutedForeground,
        modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 10.dp, bottom = 8.dp).semantics { heading() },
    )
}

/** The pushed list: a search field, then the skills and the agent's commands, a tap writes `/name`. */
@Composable
private fun SkillsAndCommands(assist: ComposerAssist, enabled: Boolean, onAssist: (AssistEvent) -> Unit) {
    CommandSearchField(assist.local.sheetQuery, onChange = { onAssist(AssistEvent.SheetQuery(it)) })
    val items = assist.sheetItems
    if (items.isEmpty()) {
        slashEmptyText(assist, assist.local.sheetQuery)?.let { MenuNote(it, Modifier.padding(horizontal = 16.dp, vertical = 14.dp)) }
        SkillsNote(assist, onAssist)
        return
    }
    listOf("Skills" to items.filterIsInstance<SlashItem.Skill>(), "Commands" to items.filterIsInstance<SlashItem.Command>())
        .filter { it.second.isNotEmpty() }
        .forEach { (heading, rows) ->
            MenuHeader(heading)
            rows.forEach { item ->
                key(item.key) {
                    SlashMenuRow(
                        SlashRow.Item(item),
                        query = assist.local.sheetQuery,
                        highlighted = false,
                        enabled = enabled,
                        onClick = { onAssist(AssistEvent.PickSlash(item, null)) },
                    )
                }
            }
        }
    SkillsNote(assist, onAssist)
}

private val PhotoShape = RoundedCornerShape(12.dp)

/**
 * "Recent photos": 76dp thumbnails in a scrolling row, a picked one ringed with a check. Without
 * access, one line offers Allow; after Android 14's partial grant a last tile asks for more.
 */
@Composable
private fun RecentPhotoRow(source: RecentPhotoSource, attached: Set<String>, enabled: Boolean) {
    val colors = TroupeTheme.colors
    when (val photos = source.photos) {
        RecentPhotos.Loading -> return
        RecentPhotos.NeedsAccess -> {
            SectionLabel("Recent photos")
            Row(
                Modifier.fillMaxWidth().padding(horizontal = 20.dp).heightIn(min = 48.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    "Show your latest photos here to attach them in one tap.",
                    style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 20.sp),
                    color = colors.mutedForeground,
                    modifier = Modifier.weight(1f),
                )
                TroupeButton(text = "Allow", onClick = source.allow, variant = TroupeButtonVariant.Secondary, enabled = enabled, modifier = Modifier.testTag("recent-photos-allow"))
            }
        }
        is RecentPhotos.Shown -> {
            if (photos.photos.isEmpty() && !photos.partial) return
            SectionLabel("Recent photos")
            Row(
                Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp).testTag("recent-photos"),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                photos.photos.forEachIndexed { index, photo ->
                    key(photo.id) {
                        val picked = photo.id in attached
                        RecentPhotoTile(photo, index = index, picked = picked, enabled = enabled, onClick = { source.toggle(photo, picked) })
                    }
                }
                if (photos.partial) {
                    Box(
                        Modifier
                            .size(76.dp)
                            .clip(PhotoShape)
                            .background(colors.muted)
                            .border(TroupeHairline.Thin, colors.border, PhotoShape)
                            .clickable(enabled = enabled, role = Role.Button, onClick = source.allow)
                            .semantics { contentDescription = "Choose more photos to show" },
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(TroupeIcons.Plus, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(22.dp))
                    }
                }
            }
        }
    }
}

@Composable
private fun RecentPhotoTile(photo: RecentPhoto, index: Int, picked: Boolean, enabled: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .size(76.dp)
            .clip(PhotoShape)
            .background(colors.muted)
            .border(if (picked) 2.dp else TroupeHairline.Thin, if (picked) colors.primary else colors.border, PhotoShape)
            .clickable(enabled = enabled, role = Role.Checkbox, onClick = onClick)
            .semantics { contentDescription = if (picked) "Recent photo ${index + 1}, attached" else "Recent photo ${index + 1}" }
            .testTag("recent-photo-$index"),
    ) {
        val thumb = photo.thumbnail
        if (thumb != null) {
            Image(thumb, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.size(76.dp))
        } else {
            Icon(TroupeIcons.ImageIcon, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(20.dp).align(Alignment.Center))
        }
        if (picked) {
            Box(
                Modifier.align(Alignment.TopEnd).padding(5.dp).size(20.dp).background(colors.primary, CircleShape),
                contentAlignment = Alignment.Center,
            ) {
                Icon(TroupeIcons.Check, contentDescription = null, tint = colors.primaryForeground, modifier = Modifier.size(12.dp))
            }
        }
    }
}

/** What an empty Commands list says; null when [SkillsNote] already says all there is to say. */
internal fun slashEmptyText(assist: ComposerAssist, filter: String): String? = when {
    filter.isNotBlank() -> "No commands or skills match “$filter”"
    assist.beforeSession && assist.skillsFailure != null -> null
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

/** `.c-tiles`: Photos, Camera, File and Repo file, 78dp tall, 8dp apart, 16dp from the sides. */
@Composable
private fun AddTiles(enabled: Boolean, canMention: Boolean, onPick: (AttachSource) -> Unit, onMention: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        AttachSource.entries.forEach { source ->
            AddTile(source.icon, source.label, "Attach ${source.label.lowercase()}", "attach-${source.name.lowercase()}", enabled, { onPick(source) }, Modifier.weight(1f))
        }
        AddTile(
            TroupeIcons.AtSign,
            "Repo file",
            if (canMention) "Mention a repo file" else "Repo file, this chat has no project folder",
            "attach-mention",
            enabled && canMention,
            onMention,
            Modifier.weight(1f),
        )
    }
}

private val AttachSource.icon: ImageVector get() = when (this) {
    AttachSource.Photo -> TroupeIcons.ImageIcon
    AttachSource.Camera -> TroupeIcons.Camera
    AttachSource.File -> TroupeIcons.Paperclip
}

/** `.c-tile`: `muted` fill, a hairline edge, the 22dp glyph over a 13/medium label. */
@Composable
private fun AddTile(icon: ImageVector, label: String, description: String, tag: String, enabled: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Column(
        modifier
            .height(78.dp)
            .clip(TileShape)
            .background(colors.muted)
            .border(TroupeHairline.Thin, colors.border, TileShape)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .alpha(if (enabled) 1f else 0.5f)
            .semantics { contentDescription = description }
            .testTag(tag),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(7.dp, Alignment.CenterVertically),
    ) {
        Icon(icon, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(22.dp))
        Text(label, style = TroupeTheme.typography.row.copy(fontSize = 13.sp, fontWeight = FontWeight.Medium), color = colors.foreground, maxLines = 1)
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

/** A muted one-line note in a menu: empty, loading or failed. */
@Composable
internal fun MenuNote(text: String, modifier: Modifier = Modifier, leading: @Composable (() -> Unit)? = null) {
    Row(modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        leading?.invoke()
        Text(text, style = TroupeTheme.typography.row.copy(fontSize = 14.sp), color = TroupeTheme.colors.mutedForeground)
    }
}
