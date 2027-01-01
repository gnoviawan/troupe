package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.chat.connectors.ChatConnectorsUi
import dev.usetroupe.android.feature.chat.connectors.ConnectorEvent
import dev.usetroupe.android.feature.chat.connectors.ConnectorsPage
import dev.usetroupe.android.feature.chat.connectors.ConnectorsRow
import dev.usetroupe.android.feature.chat.connectors.RestartFooter

/**
 * "Add": what a message can carry besides its words. The camera and the phone's latest photos are on
 * top, where a tap attaches one, again takes it out, and the sheet stays open for more. Then come the
 * phone's own pickers and the pages behind the other rows ([AddPage]). A pick on a page goes into the
 * draft and closes the sheet. [attached] holds the draft's attachment ids, so a recent photo that is
 * in it shows as picked.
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
    val page = assist.local.page
    // A sheet that was pulled down opens on its first view again.
    LaunchedEffect(visible) { if (!visible && page != null) onAssist(AssistEvent.OpenPage(null)) }
    // The page goes back to the first view as the sheet closes, and the footer must not leave before the sheet.
    val shownPage = remember { mutableStateOf(page) }.apply { if (visible) value = page }.value
    val restart = (assist.connectors?.takeIf { shownPage == AddPage.Connectors && it.viewOnly == null }?.chat as? ChatConnectorsUi.Previous)?.restart
    val onConnectors: (ConnectorEvent) -> Unit = { onAssist(AssistEvent.Connectors(it)) }
    val picked = (recent.photos as? RecentPhotos.Shown)?.photos?.count { it.id in attached } ?: 0
    TroupeMobileSheet(
        visible = visible,
        onDismissRequest = onDismiss,
        title = page?.title ?: "Add",
        path = listOfNotNull(page?.name),
        onBack = { onAssist(AssistEvent.OpenPage(null)) },
        bodyPadding = PaddingValues(),
        bodySpacing = 0.dp,
        actions = {
            if (shownPage == null && picked > 0) {
                TroupeButton(
                    text = if (picked == 1) "Add 1 photo" else "Add $picked photos",
                    onClick = onDismiss,
                    size = TroupeButtonSize.PhoneSmall,
                    modifier = Modifier.padding(end = 8.dp).testTag("attach-done"),
                )
            }
            if (shownPage == AddPage.Connectors) HeaderAction(TroupeIcons.Settings, "Manage connectors", { onConnectors(ConnectorEvent.Manage) })
        },
        // Their rows come late, or fewer are left by a search, or a switch adds a footer.
        tall = { route -> route != null && route != AddPage.Tools.name },
        pinned = { route -> AddPageSearch(route?.let(AddPage::valueOf), assist, onAssist) },
        footer = restart?.let { kind -> { _ -> RestartFooter(kind, onConnectors) } },
    ) { route ->
        when (route?.let(AddPage::valueOf)) {
            null -> FirstView(recent, attached, enabled, assist, onPick, onAssist)
            AddPage.Mention -> MentionPage(assist, enabled, onAssist)
            AddPage.Connectors -> assist.connectors?.let { ConnectorsPage(it, assist.computerName ?: "this computer", enabled, onConnectors) }
            AddPage.Skills -> SkillsPage(assist, enabled, onAssist)
            AddPage.Tools -> ToolsPage(enabled, onAssist)
        }
    }
}

@Composable
private fun FirstView(
    recent: RecentPhotoSource,
    attached: Set<String>,
    enabled: Boolean,
    assist: ComposerAssist,
    onPick: (AttachSource) -> Unit,
    onAssist: (AssistEvent) -> Unit,
) {
    PhoneRows(recent, attached, enabled, onPick)
    fun open(page: AddPage) = onAssist(AssistEvent.OpenPage(page))
    SheetRow(
        title = "Files and chats on ${assist.computerName ?: "this computer"}",
        icon = TroupeIcons.AtSign,
        chevron = true,
        enabled = enabled,
        onClick = { open(AddPage.Mention) },
        modifier = Modifier.testTag("attach-mention"),
    )
    assist.connectors?.let { ConnectorsRow(it, enabled) { open(AddPage.Connectors) } }
    SheetRow(
        title = AddPage.Skills.title,
        icon = TroupeIcons.Sparkles,
        value = skillsValue(assist),
        chevron = true,
        enabled = enabled,
        onClick = { open(AddPage.Skills) },
        modifier = Modifier.testTag("attach-skills"),
    )
    SheetRow(
        title = AddPage.Tools.title,
        icon = TroupeIcons.Wrench,
        chevron = true,
        enabled = enabled,
        onClick = { open(AddPage.Tools) },
        modifier = Modifier.testTag("attach-tools"),
    )
}

/** What comes from the phone itself: the camera, its photos and its files. */
@Composable
private fun PhoneRows(recent: RecentPhotoSource, attached: Set<String>, enabled: Boolean, onPick: (AttachSource) -> Unit) {
    val photos = recent.photos
    if (photos is RecentPhotos.NeedsAccess || photos == RecentPhotos.OnlyPicker) {
        SheetRow("Take a photo", icon = TroupeIcons.Camera, enabled = enabled, onClick = { onPick(AttachSource.Camera) }, modifier = Modifier.testTag("attach-camera"))
    } else {
        val shown = photos as? RecentPhotos.Shown ?: RecentPhotos.Shown(emptyList())
        PhotoStrip(shown, attached, enabled, onCamera = { onPick(AttachSource.Camera) }, onPhoto = recent.toggle, onMore = recent.allow)
    }
    SheetRow("Photos", icon = TroupeIcons.ImageIcon, enabled = enabled, onClick = { onPick(AttachSource.Photo) }, modifier = Modifier.testTag("attach-photo"))
    if (photos is RecentPhotos.NeedsAccess) {
        SheetRow(
            title = "Show recent photos here",
            subtitle = if (photos.blocked) "Photos are off for Troupe. Turn them on in the settings of this phone." else "Your phone asks if Troupe may see them.",
            icon = TroupeIcons.Eye,
            enabled = enabled,
            onClick = recent.allow,
            modifier = Modifier.testTag("recent-photos-allow"),
        )
    }
    SheetRow("Files on this phone", icon = TroupeIcons.Paperclip, enabled = enabled, onClick = { onPick(AttachSource.File) }, modifier = Modifier.testTag("attach-file"))
}

/** How many rows are behind Skills and commands; nothing when there are none. */
private fun skillsValue(assist: ComposerAssist): String? = when {
    assist.skillsFailure == AssistFailure.Failed -> "Couldn't load"
    else -> assist.itemCount.takeIf { it > 0 }?.toString()
}

private val PhotoSide = 74.dp

/** The camera, then the latest photos, off the edge when there are more. After Android's partial grant a last tile asks for more. */
@Composable
private fun PhotoStrip(
    photos: RecentPhotos.Shown,
    attached: Set<String>,
    enabled: Boolean,
    onCamera: () -> Unit,
    onPhoto: (RecentPhoto, Boolean) -> Unit,
    onMore: () -> Unit,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(start = LocalTextEdge.current, end = LocalTextEdge.current, top = 4.dp, bottom = 10.dp)
            .testTag("recent-photos"),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        IconTile(TroupeIcons.Camera, "Take a photo", enabled, onCamera, Modifier.testTag("attach-camera"))
        photos.photos.forEachIndexed { index, photo ->
            key(photo.id) {
                val picked = photo.id in attached
                PhotoTile(photo, index, picked, enabled, onClick = { onPhoto(photo, picked) })
            }
        }
        if (photos.partial) IconTile(TroupeIcons.Plus, "Choose more photos to show", enabled, onMore, Modifier.testTag("recent-photos-more"))
    }
}

@Composable
private fun IconTile(icon: ImageVector, label: String, enabled: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Box(
        modifier
            .size(PhotoSide)
            .clip(TroupeRadii.XxlShape)
            .background(colors.muted)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = null, tint = if (enabled) colors.secondaryForeground else colors.disabledForeground, modifier = Modifier.size(24.dp))
    }
}

@Composable
private fun PhotoTile(photo: RecentPhoto, index: Int, picked: Boolean, enabled: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    // Two rings around the photo, in the gap beside it, so a picked photo does not shrink.
    val ring = Modifier.drawBehind {
        fun ring(out: Dp, color: Color) {
            val by = out.toPx()
            drawRoundRect(color, Offset(-by, -by), Size(size.width + 2 * by, size.height + 2 * by), CornerRadius(TroupeRadii.Xxl.toPx() + by))
        }
        ring(4.dp, colors.foreground)
        ring(2.dp, colors.popover)
    }
    Box(
        Modifier
            .size(PhotoSide)
            .then(if (picked) ring else Modifier)
            .clip(TroupeRadii.XxlShape)
            .background(colors.muted)
            .clickable(enabled = enabled, role = Role.Checkbox, onClick = onClick)
            .semantics {
                contentDescription = if (picked) "Recent photo ${index + 1}, attached" else "Recent photo ${index + 1}"
                toggleableState = ToggleableState(picked)
            }
            .testTag("recent-photo-$index"),
        contentAlignment = Alignment.Center,
    ) {
        val thumb = photo.thumbnail
        if (thumb != null) {
            Image(thumb, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize())
        } else {
            Icon(TroupeIcons.ImageIcon, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(20.dp))
        }
        if (picked) {
            Box(Modifier.align(Alignment.TopEnd).padding(6.dp).size(20.dp).background(colors.foreground, TroupeRadii.Full), contentAlignment = Alignment.Center) {
                Icon(TroupeIcons.Check, contentDescription = null, tint = colors.background, modifier = Modifier.size(13.dp))
            }
        }
    }
}
