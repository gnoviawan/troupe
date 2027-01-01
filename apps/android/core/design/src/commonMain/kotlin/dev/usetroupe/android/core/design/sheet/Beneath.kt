package dev.usetroupe.android.core.design.sheet

import androidx.compose.runtime.Composable

/**
 * [content], which a screen reader is not led to while something lies over it ([covered]). TalkBack leaves out by
 * itself what is under something else; VoiceOver reads all there is.
 */
@Composable
internal expect fun Beneath(covered: () -> Boolean, content: @Composable () -> Unit)
