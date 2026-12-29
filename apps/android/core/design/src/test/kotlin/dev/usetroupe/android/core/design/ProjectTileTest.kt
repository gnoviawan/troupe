package dev.usetroupe.android.core.design

import android.graphics.Bitmap
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PixelMap
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Base64
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread
import kotlin.math.abs
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** What a project's tile shows: its icon, else its letter. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class ProjectTileTest {
    @get:Rule
    val composeRule = createComposeRule()

    private var look by mutableStateOf(ProjectLook())
    private val looks = object : ProjectLooks {
        @Composable
        override fun of(projectId: String) = look
    }

    private fun show(dark: Boolean = true, name: String = "web") = composeRule.setContent {
        TroupeTheme(dark = dark, reducedMotion = true) {
            CompositionLocalProvider(LocalProjectLooks provides looks) { Box(Modifier.testTag("tile")) { ProjectTile("p1", name) } }
        }
    }

    /** The tile once its icon had the time to be drawn, off the main thread. */
    private fun tile(of: ProjectLook): PixelMap {
        look = of
        repeat(3) {
            composeRule.waitForIdle()
            Thread.sleep(100)
        }
        return composeRule.onNodeWithTag("tile").captureToImage().toPixelMap()
    }

    private fun data(mime: String, bytes: ByteArray) = "data:$mime;base64," + Base64.getEncoder().encodeToString(bytes)

    private fun svg(body: String, box: String = "0 0 32 32") =
        data("image/svg+xml", """<svg xmlns="http://www.w3.org/2000/svg" viewBox="$box">$body</svg>""".toByteArray())

    private fun png(side: Int, color: Int) = data(
        "image/png",
        ByteArrayOutputStream().also { Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888).apply { eraseColor(color) }.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray(),
    )

    /** An icon file as old tools write it: one picture of 32 bits a pixel, blue green red alpha, no PNG inside. */
    private fun ico(side: Int, red: Int, green: Int, blue: Int): String {
        val pixels = side * side * 4
        val mask = side * 4
        val file = ByteBuffer.allocate(6 + 16 + 40 + pixels + mask).order(ByteOrder.LITTLE_ENDIAN)
        file.putShort(0).putShort(1).putShort(1)
        file.put(side.toByte()).put(side.toByte()).put(0).put(0).putShort(1).putShort(32).putInt(40 + pixels + mask).putInt(22)
        file.putInt(40).putInt(side).putInt(side * 2).putShort(1).putShort(32).putInt(0).putInt(pixels).putInt(0).putInt(0).putInt(0).putInt(0)
        repeat(side * side) { file.put(blue.toByte()).put(green.toByte()).put(red.toByte()).put(-1) }
        return data("image/x-icon", file.array())
    }

    private operator fun PixelMap.get(x: Float, y: Float): Color = this[(width * x).toInt(), (height * y).toInt()]

    private fun apart(one: Color, other: Color) = maxOf(abs(one.red - other.red), abs(one.green - other.green), abs(one.blue - other.blue))

    private fun assertColor(expected: Color, actual: Color, about: String = "") =
        assertTrue("$about: expected $expected, was $actual", apart(expected, actual) < 0.02f)

    private fun PixelMap.all() = (0 until height).flatMap { y -> (0 until width).map { x -> this[x, y] } }

    private val orange = Color(0xFFFF6600)

    @Test
    fun aProjectWithAnIconShowsItAndOneWithoutItsLetter() {
        show()
        val letter = tile(ProjectLook())
        assertEquals("a letter on the plain tile", TroupeColors.Dark.muted, letter[0.1f, 0.5f])
        assertTrue("something is written on it", letter.all().any { it.red > 0.6f })

        val icon = tile(ProjectLook(png(64, 0xFFFF6600.toInt())))
        assertEquals("the swap moves nothing", letter.width to letter.height, icon.width to icon.height)
        listOf(0.02f to 0.5f, 0.98f to 0.5f, 0.5f to 0.02f, 0.5f to 0.98f, 0.5f to 0.5f).forEach { (x, y) -> assertColor(orange, icon[x, y], "the icon fills the tile at $x, $y") }
        assertTrue("its corners are round", apart(orange, icon[0f, 0f]) > 0.2f)

        assertEquals("the icon went away on the computer", letter.all(), tile(ProjectLook()).all())
    }

    @Test
    fun whatCannotBeDrawnIsTheLetter() {
        show()
        val letter = tile(ProjectLook()).all()
        listOf(
            "not a png" to data("image/png", byteArrayOf(1, 2, 3)),
            "not base64" to "data:image/png;base64,%%%",
            "no picture" to data("text/html", "<b>x</b>".toByteArray()),
            "broken svg" to data("image/svg+xml", "<svg".toByteArray()),
            "empty svg" to svg(""),
            "svg with a script" to svg("<script>1</script><rect width='32' height='32' fill='#ff6600'/>"),
            "an address" to "https://example.com/favicon.ico",
        ).forEach { (what, icon) -> assertEquals(what, letter, tile(ProjectLook(icon)).all()) }
    }

    /** A picture in one colour, whose 32 bytes name any size: https://developers.google.com/speed/webp/docs/webp_lossless_bitstream_specification. */
    private val orange64 = "data:image/webp;base64,UklGRhgAAABXRUJQVlA4TAwAAAAvP8APEKhZ/wvQ/wA="
    private val orange16384 = "data:image/webp;base64,UklGRhgAAABXRUJQVlA4TAwAAAAv////H6hZ/wvQ/wA="

    /** What a file of a few bytes can ask for, which would hold a thread or all of the memory. */
    @Test
    fun aFileThatAsksForTooMuchIsTheLetterInTime() {
        val rect = "<rect width='32' height='32' fill='#ff6600'/>"
        val levels = 0 until 40
        val files = mapOf(
            "a gigabyte of pixels" to orange16384,
            "a pattern of a thousand billion steps" to svg("<pattern id='p' width='.00001' height='.00001' patternUnits='userSpaceOnUse'>$rect</pattern><rect width='32' height='32' fill='url(#p)'/>"),
            "a pattern whose steps are too small to add up" to svg("<pattern id='p' x='1e8' width='1' height='1' patternUnits='userSpaceOnUse'>$rect</pattern><rect x='1e8' width='1e6' height='32' fill='url(#p)'/>", box = "100000000 0 32 32"),
            "copies of copies" to svg("<defs><g id='u40'>$rect</g>" + levels.joinToString("") { "<g id='u$it'><use href='#u${it + 1}'/><use href='#u${it + 1}'/></g>" } + "</defs><use href='#u0'/>"),
            "clips of clips" to svg("<clipPath id='c40'>$rect</clipPath>" + levels.joinToString("") { "<clipPath id='c$it'>" + "<rect width='32' height='32' clip-path='url(#c${it + 1})'/>".repeat(2) + "</clipPath>" } + "<g clip-path='url(#c0)'>$rect</g>"),
            "a rule that fits in every way but the last" to svg("<style>a ${"g ".repeat(20)}rect{fill:#000}</style>" + "<g>".repeat(40) + rect + "</g>".repeat(40)),
            "the same within not()" to svg("<style>rect:not(a ${"g ".repeat(20)}rect){fill:#000}</style>" + "<g>".repeat(40) + rect + "</g>".repeat(40)),
            "a query that swallows the start of a comment" to
                svg("<title>@media prefers-color-scheme:dark <!-- {</title>" + "<g>".repeat(40) + "<style>a ${"g ".repeat(20)}rect{fill:#000}</style>$rect" + "</g>".repeat(40) + "<title>--></title>"),
            "a picture in UTF-16" to data(
                "image/svg+xml",
                "<?xml version='1.0' encoding='UTF-16BE'?>".toByteArray() +
                    "<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' viewBox='0 0 32 32'><image width='32' height='32' xlink:href='$orange64'/>$rect</svg>".toByteArray(Charsets.UTF_16BE),
            ),
            "a picture under another prefix" to
                svg("<s:image xmlns:s='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' width='32' height='32' xlink:href='$orange64'/>$rect"),
            "a rule for the one beside it" to svg("<style>g+rect{fill:#000}</style>$rect"),
            "too long a file" to svg(rect + " ".repeat(70_000)),
            "a sheet of queries without an end" to svg("<style>${"@media ".repeat(9_000)}</style>"),
        )
        assertEquals(emptyMap<String, String>(), files.mapValues { (_, icon) -> outcome(icon) }.filterValues { it != "letter" })
        assertEquals("the same bytes with a sane size", "drawn", outcome(orange64))
    }

    /** On a thread of its own, since one that goes on for ever cannot be stopped. */
    private fun outcome(icon: String): String {
        val end = AtomicReference("still busy")
        thread(isDaemon = true) { end.set(if (drawIcon(icon, 96, TroupeColors.Dark) == null) "letter" else "drawn") }.join(8_000)
        return end.get()
    }

    /** The declaration goes before anything is read, so what would be forty groups and a slow rule in UTF-7 is text that no one draws. */
    @Test
    fun tagsInAnotherEncodingAreOnlyWords() {
        fun file(words: String) = data(
            "image/svg+xml",
            ("<?xml version='1.0' encoding='UTF-7'?><svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'>$words<rect width='32' height='16' fill='#ff6600'/></svg>").toByteArray(),
        )
        val words = "+ADw-g+AD4-".repeat(40) + "+ADw-style+AD4-a ${"g ".repeat(20)}rect{fill:#000}+ADw-/style+AD4-"
        assertEquals("drawn", outcome(file(words)))
        fun pixels(icon: String) = drawIcon(icon, 96, TroupeColors.Dark)!!.image.toPixelMap().buffer
        assertArrayEquals(pixels(file("")), pixels(file(words)))
    }

    @Test
    fun whatIconsAreMadeOfIsStillDrawn() {
        val rect = "<rect width='32' height='32' fill='#ff6600'/>"
        val icons = mapOf(
            "a clip" to svg("<clipPath id='c'><use href='#r'/></clipPath><defs><rect id='r' width='32' height='32'/></defs><g clip-path='url(#c)'>$rect</g>"),
            "a pattern" to svg("<pattern id='p' width='8' height='8' patternUnits='userSpaceOnUse'>$rect</pattern><rect width='32' height='32' fill='url(#p)'/>"),
            "a name with a plus beside a style" to svg("<title>C++</title><style>rect{fill:#ff6600}</style><rect width='32' height='32'/>"),
            "a declaration and a doctype" to data(
                "image/svg+xml",
                ("<?xml version='1.0' encoding='UTF-8'?><!-- made by hand --><!DOCTYPE svg PUBLIC '-//W3C//DTD SVG 1.1//EN' 'http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd'>" +
                    "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'>$rect</svg>").toByteArray(),
            ),
            "a rule for a shape in a group" to svg("<style>/* mark */ .a > g rect{fill:#ff6600}</style><g class='a'><g><rect width='32' height='32'/></g></g>"),
        )
        assertEquals(emptyMap<String, String>(), icons.mapValues { (_, icon) -> outcome(icon) }.filterValues { it != "drawn" })
    }

    @Test
    fun anOldIconFileIsDrawn() {
        show()
        assertColor(orange, tile(ProjectLook(ico(16, 0xFF, 0x66, 0x00)))[0.5f, 0.5f])
    }

    @Test
    fun aBlackMarkOnNothingStandsOnALightTileInTheDark() {
        show(dark = true)
        val tile = tile(ProjectLook(svg("<circle cx='16' cy='16' r='8' fill='#000'/>")))
        assertColor(Color.Black, tile[0.5f, 0.5f], "the mark")
        assertColor(TroupeColors.Dark.foreground, tile[0.1f, 0.5f], "beside it")
    }

    @Test
    fun aWhiteMarkOnNothingStandsOnADarkTileInTheLight() {
        show(dark = false)
        val tile = tile(ProjectLook(svg("<circle cx='16' cy='16' r='8' fill='#fff'/>")))
        assertColor(Color.White, tile[0.5f, 0.5f], "the mark")
        assertColor(TroupeColors.Light.foreground, tile[0.1f, 0.5f], "beside it")
    }

    @Test
    fun aWideLogoIsWhole() {
        show()
        val tile = tile(ProjectLook(svg("<rect width='30' height='30' fill='#ff6600'/><rect x='90' width='30' height='30' fill='#ff6600'/>", box = "0 0 120 30")))
        assertColor(orange, tile[0.1f, 0.5f], "its start")
        assertColor(orange, tile[0.9f, 0.5f], "its end")
        assertColor(TroupeColors.Dark.muted, tile[0.1f, 0.2f], "over it")
    }

    private val themed = svg("<style>path{fill:#ff6600}@media (prefers-color-scheme: dark){path{fill:#00ff66}}</style><path d='M0 0h32v32H0z'/>")

    @Test
    fun anIconWithAStyleForTheDarkThemeHasItThere() {
        show(dark = true)
        assertColor(Color(0xFF00FF66), tile(ProjectLook(themed))[0.5f, 0.5f])
    }

    @Test
    fun andNotInTheLightOne() {
        show(dark = false)
        assertColor(orange, tile(ProjectLook(themed))[0.5f, 0.5f])
    }

    @Test
    fun aPickedColourIsUnderTheLetterAndNeverUnderAnIcon() {
        show()
        val plain = tile(ProjectLook()).all()
        assertColor(Color(0xFF4D1E7D), tile(ProjectLook(color = "purple"))[0.1f, 0.5f])
        assertEquals("every project starts out blue", plain, tile(ProjectLook(color = "blue")).all())
        assertEquals("a colour this app does not know", plain, tile(ProjectLook(color = "teal")).all())
        assertColor(TroupeColors.Dark.muted, tile(ProjectLook(svg("<circle cx='16' cy='16' r='8' fill='#ff6600'/>"), color = "purple"))[0.1f, 0.5f])
    }

    @Test
    fun theLetterIsTheFirstOneAPersonReads() {
        assertEquals("W", projectLetter("  web"))
        assertEquals("U\u0308", projectLetter("u\u0308ber"))
        assertEquals("\uD83D\uDE80", projectLetter("\uD83D\uDE80 launch"))
        assertEquals("?", projectLetter(" "))
    }
}
