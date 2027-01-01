package dev.usetroupe.android.feature.chat.transcript.media

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test

/** Where a destination an agent writes leads (`resolveLocalImagePath`, `chat-markdown-images.ts`). */
class MediaPlaceTest {
    private val place = MediaPlace("host-a", "/work/alpha")

    private fun path(written: String, at: MediaPlace? = place): String? = ComputerFile.of(mediaAddress(written, at))?.path

    @Test
    fun `a path is looked up in the folder of the chat`() {
        assertEquals("/work/alpha/charts/sales.png", path("charts/sales.png"))
        assertEquals("/work/alpha/sales.png", path("./docs/../sales.png"))
        assertEquals("/work/beta/sales.png", path("../beta/sales.png"))
        assertEquals("/tmp/sales.png", path("/tmp/sales.png"))
        assertEquals("/tmp/my sales.png", path("file:///tmp/my%20sales.png"))
        assertEquals("/work/alpha/~/sales.png", path("~/sales.png"))
        assertEquals("C:/work/sales.png", path("C:\\work\\sales.png"))
        assertEquals("C:/work/sales.png", path("file:///C:/work/sales.png"))
    }

    @Test
    fun `a path on a Windows computer is looked up as it is written there`() {
        val windows = MediaPlace("host-a", "C:\\Users\\me\\video-suite")
        listOf("out/a.png", "out\\a.png", ".\\out\\a.png", "./out/a.png", "..\\video-suite\\out\\a.png")
            .forEach { assertEquals(it, "C:/Users/me/video-suite/out/a.png", path(it, windows)) }
        assertEquals("C:/Users/me/other/a.png", path("..\\other\\a.png", windows))
        listOf("C:/Users/me/my a.png", "C:\\Users\\me\\my a.png", "file:///C:/Users/me/my%20a.png", "file:///C%3A/Users/me/my%20a.png", "file://C:/Users/me/my%20a.png")
            .forEach { assertEquals(it, "C:/Users/me/my a.png", path(it, windows)) }
        assertEquals("d:/shots/a.png", path("d:\\shots\\a.png", windows))
        assertEquals("C:/proj/_out/.tmp/a.png", path("C:\\proj\\_out\\.tmp\\a.png", windows))
        assertEquals("C:/a.png", path("..\\..\\..\\..\\a.png", windows))
    }

    @Test
    fun `an escaped backslash is one on the way to a file`() {
        listOf("file:///C:%5CUsers%5Cme%5Cmy%20a.png", "C:%5CUsers%5Cme%5Cmy%20a.png", "file:///C%3a%5cUsers%5cme%5cmy%20a.png")
            .forEach { assertEquals(it, "C:/Users/me/my a.png", path(it, MediaPlace("host-a", "C:\\work"))) }
    }

    @Test
    fun `a chat in a folder of a share finds its pictures there`() {
        listOf("\\\\wsl.localhost\\Ubuntu\\home\\me\\proj", "//wsl.localhost/Ubuntu/home/me/proj/").map { MediaPlace("host-a", it) }.forEach { wsl ->
            listOf("out/a.png", "out\\a.png", ".\\out\\a.png", "../proj/out/a.png")
                .forEach { assertEquals(it, "//wsl.localhost/Ubuntu/home/me/proj/out/a.png", path(it, wsl)) }
            assertEquals("nothing climbs over the share", "//wsl.localhost/Ubuntu/a.png", path("../../../../../../a.png", wsl))
        }
        assertEquals("//server/share/a.png", path("a.png", MediaPlace("host-a", "\\\\server\\share")))
    }

    @Test
    fun `a share an agent names itself stays out of reach`() {
        val share = MediaPlace("host-a", "\\\\server\\share\\proj")
        listOf("\\\\server\\share\\proj\\a.png", "%5C%5Cserver%5Cshare%5Ca.png", "/%5Cserver/share/a.png", "file://%5C%5Cserver/share/a.png", "file:////server/share/a.png").forEach {
            assertFalse(it, path(it, share).orEmpty().startsWith("//"))
        }
    }

    @Test
    fun `a name is read as the agent meant it`() {
        assertEquals("/work/alpha/my sales.png", path("my sales.png"))
        assertEquals("/work/alpha/penjualan é.png", path("penjualan%20%C3%A9.png"))
        assertEquals("/work/alpha/100% done.png", path("100% done.png"))
        assertEquals("/work/alpha/a#1.png", path("a#1.png"))
        assertEquals("/work/alpha/sales.png", path("sales.png?v=2"))
        assertEquals("/work/alpha/a%2Fb.png", path("a%2Fb.png"))
    }

    @Test
    fun `what is on no disk of this computer leads nowhere`() {
        listOf("", "//server/share/a.png", "\\\\server\\share\\a.png", "file://server/a.png", "http://example.test/a.png", "ftp://a/b.png", "/tmp/voice.mp3")
            .forEach { assertEquals(it, "", mediaAddress(it, place)) }
        assertEquals("", mediaAddress("sales.png", MediaPlace("host-a", null)))
        assertEquals("", mediaAddress("/tmp/sales.png", null))
    }

    @Test
    fun `an agent cannot name another computer`() {
        assertEquals("", mediaAddress(ComputerFile("host-b", "/etc/logo.png").address, place))
        assertNull(ComputerFile.of("https://example.test/a.png"))
    }

    @Test
    fun `an address of the web stays as it is`() {
        assertEquals("https://example.test/a.png?x=1", mediaAddress(" https://example.test/a.png?x=1 ", null))
        assertEquals("data:image/png;base64,AAAA", mediaAddress("data:image/png;base64,AAAA", place))
    }

    @Test
    fun `a file of the computer opens in the viewer under its name`() {
        val file = replyMediaItem("charts/a#1.png", "", place)
        val clip = replyMediaItem("run.mp4", "The run", place)
        assertEquals(listOf(ReplyMediaKind.Image to "a#1.png", ReplyMediaKind.Video to "The run"), listOf(file, clip).map { it.kind to it.name })
        assertEquals(listOf(file, clip), lightboxItems(listOf(file, replyMediaItem("http://example.test/b.png", "b", place), clip)))
    }

    @Test
    fun `the reason is in the words of the desktop`() {
        assertEquals("Sales was not found", mediaFailureText("Sales", MediaFailure.NotFound))
        assertEquals("Sales is too large to show inline (28.6 MB, limit 25.0 MB)", mediaFailureText("Sales", MediaFailure.TooLarge(30_000_000, 26_214_400)))
        assertEquals("Run is too large to play inline", mediaFailureText("Run", MediaFailure.TooLarge(null, null), plays = true))
        assertEquals("Sales is too large to show here", mediaFailureText("Sales", MediaFailure.TooManyPixels))
        assertEquals("Sales couldn't be read", mediaFailureText("Sales", MediaFailure.NoAnswer))
        assertEquals("Update Troupe on this computer to see Sales", mediaFailureText("Sales", MediaFailure.HostTooOld))
        assertEquals("Update Troupe on this computer to play Run", mediaFailureText("Run", MediaFailure.HostTooOld, plays = true))
        assertEquals("The iPhone app can't play Run yet", mediaFailureText("Run", MediaFailure.NoPlayer, plays = true))
        assertEquals("Sales shows here once this computer is connected", mediaFailureText("Sales", MediaFailure.Away))
    }

    @Test
    fun `a missing picture is looked for while the agent works and a little after`() {
        assertEquals(listOf(1_000L, 2_000L, 4_000L, 8_000L, 15_000L, 15_000L), (0..5).map { retryPause(MediaFailure.NotFound, it, works = true) })
        assertEquals(listOf(1_000L, 3_000L, 8_000L, 15_000L, 30_000L, null), (0..5).map { retryPause(MediaFailure.NotFound, it, works = false) })
        assertEquals(15_000L, retryPause(MediaFailure.NoAnswer, 40, works = false))
        assertNull(retryPause(MediaFailure.TooLarge(2, 1), 0, works = true))
        assertNull(retryPause(MediaFailure.TooManyPixels, 0, works = true))
        assertNull(retryPause(MediaFailure.HostTooOld, 0, works = true))
    }

    @Test
    fun `only three locked answers in a row are final`() {
        val retries = Retries(works = true)
        val answers = listOf(MediaFailure.Locked, MediaFailure.Locked, MediaFailure.NotFound, MediaFailure.Locked, MediaFailure.Locked, MediaFailure.Locked)
        assertEquals(listOf(1_000L, 2_000L, 4_000L, 8_000L, 15_000L, null), answers.map(retries::pause))
    }

    @Test
    fun `a look while the computer is away is no try`() {
        val retries = Retries(works = false)
        repeat(20) { assertEquals(1_000L, retries.pause(MediaFailure.Away)) }
        assertEquals(listOf(1_000L, 3_000L), List(2) { retries.pause(MediaFailure.NotFound) })
    }
}
