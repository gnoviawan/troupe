package dev.usetroupe.android.platform

import android.Manifest
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable

/** Hears the system's way back while [enabled]. A phone without one never calls it. */
@Composable
internal fun OnSystemBack(enabled: Boolean, onBack: () -> Unit) = BackHandler(enabled, onBack)

/** The system's question whether the app may show notifications; [onAnswer] when it was answered. Below Android 13 there is none to ask. */
@Composable
internal fun rememberNotificationQuestion(onAnswer: () -> Unit): () -> Unit {
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { onAnswer() }
    return { if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) ask.launch(Manifest.permission.POST_NOTIFICATIONS) }
}
