package dev.usetroupe.android.feature.chat.composer

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import android.speech.SpeechRecognizer
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.core.content.ContextCompat

@Composable
internal fun rememberDictationPhone(): DictationPhone {
    val context = LocalContext.current
    return remember(context) { AndroidDictationPhone(context) }
}

private class AndroidDictationPhone(private val context: Context) : DictationPhone {
    override val microphone = ContextMicrophone(context)

    override fun engine(): SpeechEngine? = if (SpeechRecognizer.isRecognitionAvailable(context)) AndroidSpeechEngine(context) else null

    override fun languages(): PhoneLanguages = phoneLanguages(context)

    @Composable
    override fun OnMicrophone(onAnswer: (granted: Boolean) -> Unit) {
        val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission(), onAnswer)
        microphone.request = { permission.launch(Manifest.permission.RECORD_AUDIO) }
    }
}

/** Keeps the screen from going dark by itself while [on]. */
@Composable
internal fun KeepScreenOn(on: Boolean) {
    val view = LocalView.current
    DisposableEffect(view, on) {
        view.keepScreenOn = on
        onDispose { view.keepScreenOn = false }
    }
}

private class ContextMicrophone(private val context: Context) : Microphone {
    var request: () -> Unit = {}

    override val granted: Boolean
        get() = ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    override fun ask() = request()

    override fun askAgain() {
        val activity = context.findActivity()
        if (activity == null || activity.shouldShowRequestPermissionRationale(Manifest.permission.RECORD_AUDIO)) {
            request()
        } else {
            context.startActivity(
                Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null))
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        }
    }
}

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}
