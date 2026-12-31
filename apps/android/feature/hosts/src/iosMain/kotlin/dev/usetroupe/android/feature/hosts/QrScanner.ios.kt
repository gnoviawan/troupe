package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier

internal actual val scansCodes = false

/** The iPhone app does not scan yet, and offers it nowhere ([scansCodes]). */
@Composable
internal actual fun QrScannerPreview(modifier: Modifier, torchOn: Boolean, onCode: (String) -> Unit) = Box(modifier)

@Composable
actual fun rememberCameraPermissionPrompt(onResult: (Boolean) -> Unit): () -> Unit {
    val answer by rememberUpdatedState(onResult)
    return remember { { answer(false) } }
}
