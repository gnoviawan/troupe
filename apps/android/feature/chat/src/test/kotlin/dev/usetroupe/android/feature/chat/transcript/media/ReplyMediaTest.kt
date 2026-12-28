package dev.usetroupe.android.feature.chat.transcript.media

import dev.usetroupe.android.core.design.DataUrl
import dev.usetroupe.android.core.design.parseDataUrl
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ReplyMediaTest {
    @Test
    fun kindFollowsDataMimeThenExtension() {
        assertEquals(ReplyMediaKind.Image, replyMediaKind("https://example.test/shot.png"))
        assertEquals(ReplyMediaKind.Video, replyMediaKind("https://example.test/clip.mp4"))
        assertEquals(ReplyMediaKind.Video, replyMediaKind("https://example.test/a/clip.WEBM?t=3#x"))
        assertEquals(ReplyMediaKind.Video, replyMediaKind("data:video/mp4;base64,AAAA"))
        assertEquals(ReplyMediaKind.Audio, replyMediaKind("data:audio/mpeg;base64,AAAA"))
        assertEquals(ReplyMediaKind.Image, replyMediaKind("data:image/png;base64,AAAA"))
        assertEquals(ReplyMediaKind.Image, replyMediaKind("https://example.test/render"))
        assertEquals(ReplyMediaKind.Image, replyMediaKind("https://clip.mp4/"))
        assertEquals(ReplyMediaKind.Image, replyMediaKind("https://example.test/.mp4"))
    }

    @Test
    fun httpsAudioExtensionsPlayAsAudio() {
        assertEquals(ReplyMediaKind.Audio, replyMediaKind("https://example.test/narration.mp3"))
        assertEquals(ReplyMediaKind.Audio, replyMediaKind("https://example.test/voice.m4a"))
    }

    @Test
    fun gridShapeFollowsImageCount() {
        assertNull(imageGrid(0))
        assertEquals(ImageGrid.Single, imageGrid(1))
        assertEquals(ImageGrid.SideBySide, imageGrid(2))
        assertEquals(ImageGrid.Mosaic(hidden = 0), imageGrid(3))
        assertEquals(ImageGrid.Mosaic(hidden = 2), imageGrid(5))
    }

    @Test
    fun segmentsOpenTheSameIndicesTheLightboxPages() {
        val a = replyMediaItem("https://example.test/a.png", "a")
        val b = replyMediaItem("https://example.test/b.png", "b")
        val video = replyMediaItem("https://example.test/c.mp4", "c")
        val audio = replyMediaItem("data:audio/mpeg;base64,AAAA", "d")
        val local = replyMediaItem("/home/me/e.png", "e")
        val f = replyMediaItem("https://example.test/f.png", "f")
        val items = listOf(a, b, video, audio, local, f)

        assertEquals(
            listOf(
                MediaSegment.Images(listOf(a, b), firstOpenIndex = 0),
                MediaSegment.Video(video, openIndex = 2),
                MediaSegment.Audio(audio),
                MediaSegment.Unloadable(local),
                MediaSegment.Images(listOf(f), firstOpenIndex = 3),
            ),
            mediaSegments(items),
        )
        assertEquals(listOf(a, b, video, f), lightboxItems(items))
    }

    @Test
    fun durationsReadAsClockTimes() {
        assertEquals("0:24", formatDuration(24_000))
        assertEquals("0:41", formatDuration(41_900))
        assertEquals("1:05", formatDuration(65_000))
        assertEquals("1:05:09", formatDuration(3_909_000))
        assertEquals("0:00", formatDuration(999))
        assertEquals("0:00", formatDuration(-5))
    }

    @Test
    fun sizesMatchThePwaFormatter() {
        assertEquals("512 B", formatFileSize(512))
        assertEquals("1023 B", formatFileSize(1023))
        assertEquals("1.0 KB", formatFileSize(1024))
        assertEquals("212.0 KB", formatFileSize(217_088))
        assertEquals("1.5 MB", formatFileSize(1_572_864))
        assertEquals("2.0 GB", formatFileSize(2_147_483_648))
    }

    @Test
    fun dataUrlsSplitIntoMimeAndPayload() {
        val png = parseDataUrl("data:image/png;base64,aGk=")
        assertEquals(DataUrl("image/png", base64 = true, payload = "aGk="), png)
        assertArrayEquals("hi".toByteArray(), png?.bytes())

        val upper = parseDataUrl(" DATA:Image/PNG;charset=x;BASE64,aGk= ")
        assertEquals(DataUrl("image/png", base64 = true, payload = "aGk="), upper)

        val text = parseDataUrl("data:text/plain,a%20b")
        assertEquals(DataUrl("text/plain", base64 = false, payload = "a%20b"), text)
        assertArrayEquals("a b".toByteArray(), text?.bytes())

        assertEquals("", parseDataUrl("data:;base64,aGk=")?.mime)
        assertNull(parseDataUrl("data:image/png"))
        assertNull(parseDataUrl("https://example.test/a.png"))
    }

    @Test
    fun mimeComesFromDataUrlOrExtension() {
        assertEquals("audio/wav", mediaMime("data:audio/wav;base64,AAAA"))
        assertEquals("video/quicktime", mediaMime("https://example.test/take.mov?dl=1"))
        assertNull(mediaMime("https://example.test/render"))
    }

    @Test
    fun onlyHttpsAndDataUrlsLoad() {
        assertTrue(isLoadableMediaUrl("https://example.test/a.png"))
        assertTrue(isLoadableMediaUrl("data:image/png;base64,AAAA"))
        assertEquals(false, isLoadableMediaUrl("http://example.test/a.png"))
        assertEquals(false, isLoadableMediaUrl("/home/me/a.png"))
    }

    @Test
    fun waveformIsStablePerSeedAndInRange() {
        val first = waveformLevels(42, 64)
        assertArrayEquals(first, waveformLevels(42, 64), 0f)
        assertTrue(first.all { it in 0.25f..1f })
        assertTrue(!first.contentEquals(waveformLevels(43, 64)))
    }

    @Test
    fun loneImageAspectIsClamped() {
        assertEquals(1.5f, singleImageAspect(1500, 1000), 0.001f)
        assertEquals(0.75f, singleImageAspect(1080, 2400), 0.001f)
        assertEquals(2f, singleImageAspect(3000, 500), 0.001f)
        assertEquals(DEFAULT_IMAGE_ASPECT, singleImageAspect(0, 0), 0.001f)
    }
}
