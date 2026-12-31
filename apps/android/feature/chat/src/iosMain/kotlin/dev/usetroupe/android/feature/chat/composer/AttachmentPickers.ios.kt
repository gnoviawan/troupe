package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Composable

/** The iPhone app does not pick photos and files yet, so the Add sheet has no rows for them. */
internal actual val PicksFiles: Boolean get() = false

@Composable
internal actual fun rememberAttachmentPickers(onAssist: (AssistEvent) -> Unit): (AttachSource) -> Unit = {}
