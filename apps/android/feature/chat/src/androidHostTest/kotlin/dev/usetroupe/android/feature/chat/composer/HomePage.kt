package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

/** Home's composer over an empty page, open as after a tap, with its sheets. */
@Composable
internal fun HomePage(
    state: LauncherUiState,
    onEvent: (LauncherEvent) -> Unit = {},
    voice: VoiceInput = rememberVoiceInput(state::dictationVocabulary),
) {
    Box(Modifier.fillMaxSize()) {
        HomeComposer(
            state,
            onEvent,
            voice = voice,
            opening = rememberComposerOpening(open = true),
            modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 8.dp),
        )
        LauncherOverlays(state, onEvent)
    }
}
