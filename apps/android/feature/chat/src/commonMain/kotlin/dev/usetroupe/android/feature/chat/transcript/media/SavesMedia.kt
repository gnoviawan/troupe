package dev.usetroupe.android.feature.chat.transcript.media

/** Whether this phone keeps [item] among its photos and videos. What it does not can still be shared. */
internal expect fun savesMedia(item: ReplyMediaItem): Boolean
