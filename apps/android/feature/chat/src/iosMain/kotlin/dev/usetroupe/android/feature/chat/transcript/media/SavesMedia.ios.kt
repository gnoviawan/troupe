package dev.usetroupe.android.feature.chat.transcript.media

private val Videos = setOf("video/mp4", "video/quicktime")

/** Photos plays no other video. A picture it does not take is added as a PNG. */
internal actual fun savesMedia(item: ReplyMediaItem): Boolean = item.kind != ReplyMediaKind.Video || mediaMime(item.url).let { it == null || it in Videos }
