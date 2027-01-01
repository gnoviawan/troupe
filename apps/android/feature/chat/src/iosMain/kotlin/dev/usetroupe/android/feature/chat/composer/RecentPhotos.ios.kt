package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Composable

private val Picker = RecentPhotoSource(RecentPhotos.OnlyPicker, allow = {}, toggle = { _, _ -> })

/** None: the app does not ask to see the photo library, and the system's picker needs no permission. */
@Composable
internal actual fun rememberRecentPhotos(visible: Boolean, onAssist: (AssistEvent) -> Unit): RecentPhotoSource = Picker
