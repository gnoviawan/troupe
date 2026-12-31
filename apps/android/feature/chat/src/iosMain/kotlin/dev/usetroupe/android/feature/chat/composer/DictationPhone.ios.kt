package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import platform.UIKit.UIApplication

@Composable
internal actual fun rememberDictationPhone(): DictationPhone = NoDictation

/** The iPhone app does not listen yet. Without an engine the composer shows no microphone. */
private object NoDictation : DictationPhone {
    override val microphone = object : Microphone {
        override val granted = false

        override fun ask() = Unit

        override fun askAgain() = Unit
    }

    override fun engine(): SpeechEngine? = null

    override fun languages() = PhoneLanguages(locales = emptyList())

    @Composable
    override fun OnMicrophone(onAnswer: (granted: Boolean) -> Unit) = Unit
}

@Composable
internal actual fun KeepScreenOn(on: Boolean) {
    DisposableEffect(on) {
        UIApplication.sharedApplication.idleTimerDisabled = on
        onDispose { UIApplication.sharedApplication.idleTimerDisabled = false }
    }
}
