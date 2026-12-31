package dev.usetroupe.android.feature.chat.transcript.media

actual val playsInParts = false

internal fun PlayState.Playable.source(): String = when (this) {
    is PlayState.Ready -> source
    is PlayState.InParts -> error("This phone gets its videos whole")
}
