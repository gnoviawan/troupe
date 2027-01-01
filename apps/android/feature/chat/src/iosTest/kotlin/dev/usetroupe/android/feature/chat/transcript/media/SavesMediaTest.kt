package dev.usetroupe.android.feature.chat.transcript.media

import kotlin.test.Test
import kotlin.test.assertEquals

class SavesMediaTest {
    @Test
    fun onlyWhatPhotosTakesIsOfferedToSave() {
        val names = listOf("a.png", "a.svg", "a.ico", "a.mp4", "a.mov", "a.webm", "a.ogv").map { "https://example.com/$it" }
        assertEquals(listOf(true, true, true, true, true, false, false), names.map { savesMedia(ReplyMediaItem(replyMediaKind(it), it, "")) })
    }
}
