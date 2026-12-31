package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Composable

private val NoPhotos = RecentPhotoSource(RecentPhotos.NeedsAccess(), allow = {}, toggle = { _, _ -> })

/** Not shown: see [PicksFiles]. */
@Composable
internal actual fun rememberRecentPhotos(visible: Boolean, onAssist: (AssistEvent) -> Unit): RecentPhotoSource = NoPhotos
