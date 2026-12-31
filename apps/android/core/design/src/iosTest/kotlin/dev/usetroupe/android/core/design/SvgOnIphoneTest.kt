package dev.usetroupe.android.core.design

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.PixelMap
import androidx.compose.ui.graphics.toPixelMap
import kotlin.math.abs
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds
import kotlin.time.measureTime
import platform.Foundation.NSFileManager
import platform.Foundation.NSProcessInfo
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSUUID

/** What Skia draws of the files that the Android tests give to AndroidSVG. */
class SvgOnIphoneTest {
    private val orange = Color(0xFFFF6600)
    private val rect = "<rect width='32' height='32' fill='#ff6600'/>"

    private fun svg(body: String, root: String = "viewBox='0 0 32 32'") = "<svg xmlns='http://www.w3.org/2000/svg' $root>$body</svg>"

    private fun drawn(svg: String, dark: Boolean = true): PixelMap? = drawSvgFile(svg, 96, dark)?.toPixelMap()

    /** Only against a file that never ends: what a file may ask for is counted ([SvgMeter]), and a Mac can be slow. */
    private fun inTime(what: String, time: Duration) {
        println("$time $what")
        assertTrue(time < 5.seconds, "$what took $time")
    }

    private fun assertColor(expected: Color, actual: Color, about: String) = assertTrue(
        maxOf(abs(expected.red - actual.red), abs(expected.green - actual.green), abs(expected.blue - actual.blue), abs(expected.alpha - actual.alpha)) < 0.02f,
        "$about: expected $expected, was $actual",
    )

    @Test
    fun whatIconsAreMadeOfIsDrawn() {
        mapOf(
            "a shape" to svg(rect),
            "a size and no box" to svg(rect, "width='32' height='32px'"),
            "a size beside a box" to svg(rect, "width='500' height='500' viewBox='0 0 32 32'"),
            "a clip" to svg("<clipPath id='c'><use href='#r'/></clipPath><defs><rect id='r' width='32' height='32'/></defs><g clip-path='url(#c)'>$rect</g>"),
            "a pattern" to svg("<pattern id='p' width='8' height='8' patternUnits='userSpaceOnUse'>$rect</pattern><rect width='32' height='32' fill='url(#p)'/>"),
            "a copy" to svg("<defs><g id='r'>$rect</g></defs><use href='#r'/>"),
            "a symbol" to svg("<symbol id='r' viewBox='0 0 32 32'>$rect</symbol><use href='#r'/>"),
            "a name with a plus beside a style" to svg("<title>C++</title><style>rect{fill:#ff6600}</style><rect width='32' height='32'/>"),
            "a style in CDATA" to svg("<style><![CDATA[.a{fill:#ff6600}]]></style><rect class='a' width='32' height='32'/>"),
            "a declaration and a doctype" to
                "<?xml version='1.0' encoding='UTF-8'?><!-- made by hand --><!DOCTYPE svg PUBLIC '-//W3C//DTD SVG 1.1//EN' 'http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd'>" + svg(rect),
            "a rule for a shape in a group" to svg("<style>/* mark */ .a > g rect{fill:#ff6600}</style><g class='a'><g><rect width='32' height='32'/></g></g>"),
            "the more exact rule" to svg("<style>#r{fill:#ff6600}.b{fill:#00f}rect{fill:#0f0}</style><rect id='r' class='b' fill='#fff' width='32' height='32'/>"),
            "its own style over every rule" to svg("<style>#r{fill:#0f0}</style><rect id='r' style='fill:#ff6600' width='32' height='32'/>"),
            "a wide colour" to svg("<rect width='32' height='32' style='fill:#000;fill:color(display-p3 1 0.4 0)'/>"),
        ).forEach { (what, file) ->
            val picture = assertNotNull(drawn(file), what)
            listOf(4 to 4, 48 to 48, 91 to 91).forEach { (x, y) -> assertColor(orange, picture[x, y], "$what at $x, $y") }
        }
    }

    @Test
    fun aRuleForAnotherPlaceDoesNotFit() {
        val file = svg("<style>.a > rect{fill:#000}b rect{fill:#000}rect:hover{fill:#000}g+rect{fill:#000}@media print{rect{fill:#000}}</style><g class='a'><g>$rect</g></g>")
        assertColor(orange, assertNotNull(drawn(file))[48, 48], "the shape's own colour")
    }

    @Test
    fun aRuleNamesATagAnIdAndClasses() {
        fun fill(selector: String) = assertNotNull(drawn(svg("<style>/* one */ $selector{fill:#ff6600} /* open</style><rect id='i' class='a b-1' width='32' height='32' fill='#00f'/>")))[48, 48]
        for (fits in listOf("rect", "*", ".a", "#i", "rect.a.b-1#i", ".b-1.a", "*.a", "g,rect")) assertColor(orange, fill(fits), fits)
        for (not in listOf("rect.c", ".a.", "1rect", ".a[x]", "rect#j", "circle.a", "**")) assertColor(Color.Blue, fill(not), not)
    }

    @Test
    fun theThemeOfTheAppPicksThePartOfTheSheet() {
        val file = svg("<style>path{fill:#ff6600}@media (prefers-color-scheme: dark){path{fill:#00ff66}}</style><path d='M0 0h32v32H0z'/>")
        assertColor(Color(0xFF00FF66), assertNotNull(drawn(file, dark = true))[48, 48], "dark")
        assertColor(orange, assertNotNull(drawn(file, dark = false))[48, 48], "light")
    }

    @Test
    fun aWideLogoIsWhole() {
        val picture = assertNotNull(drawn(svg("<rect width='30' height='30' fill='#ff6600'/><rect x='90' width='30' height='30' fill='#ff6600'/>", "viewBox='0 0 120 30'")))
        assertColor(orange, picture[4, 48], "its start")
        assertColor(orange, picture[91, 48], "its end")
        assertEquals(0f, picture[4, 20].alpha, "over it")
    }

    /** What a file of a few bytes can ask for. Here nothing can stop Skia, so none of it may reach it. */
    @Test
    fun aFileThatAsksForTooMuchIsRefusedInTime() {
        val levels = 0 until 40
        mapOf(
            "copies of copies" to svg("<defs><g id='u40'>$rect</g>" + levels.joinToString("") { "<g id='u$it'><use href='#u${it + 1}'/><use href='#u${it + 1}'/></g>" } + "</defs><use href='#u0'/>"),
            "a copy of itself" to svg("<g id='a'><use href='#a'/>$rect</g>"),
            "two copies of each other" to svg("<g id='a'><use href='#b'/></g><g id='b'><use href='#a'/></g>$rect"),
            "a clip by itself" to svg("<clipPath id='c'><rect width='32' height='32' clip-path='url(#c)'/></clipPath><g clip-path='url(#c)'>$rect</g>"),
            "a paint of itself" to svg("<pattern id='p' width='8' height='8'><rect width='8' height='8' fill='url(#p)'/></pattern><rect width='32' height='32' fill='url(#p)'/>"),
            "clips of clips" to svg("<clipPath id='c40'>$rect</clipPath>" + levels.joinToString("") { "<clipPath id='c$it'>" + "<rect width='32' height='32' clip-path='url(#c${it + 1})'/>".repeat(2) + "</clipPath>" } + "<g clip-path='url(#c0)'>$rect</g>"),
            "a pattern of patterns" to
                svg((0 until 6).joinToString("") { "<pattern id='p$it' width='32' height='32' patternUnits='userSpaceOnUse'><g fill='url(#p${it + 1})'>${"<rect width='1' height='1'/>".repeat(50)}</g></pattern>" } + "<pattern id='p6'>$rect</pattern><rect width='32' height='32' fill='url(#p0)'/>"),
            "tags within tags" to svg("<g>".repeat(4_000) + rect + "</g>".repeat(4_000)),
            "an entity" to "<!DOCTYPE svg [<!ENTITY a 'b'>]>" + svg(rect).replace("<rect", "<!ENTITY a><rect"),
            "a script" to svg("<script>1</script>$rect"),
            "a picture" to svg("<image width='32' height='32' href='https://example.com/a.png'/>$rect"),
            "a picture under another prefix" to svg("<s:image xmlns:s='http://www.w3.org/2000/svg' width='32' height='32'/>$rect"),
            "a broken file" to "<svg",
            "too long a file" to svg(rect + " ".repeat(70_000)),
            // In a row they once overflowed the stack. With so many tags they are also too much to compare.
            "a rule of ten thousand classes" to svg("<style>${".a".repeat(10_000)}{fill:#000}</style>" + rect.replace("32", "9").repeat(300)),
            "a sheet of queries without an end" to svg("<style>${"@media ".repeat(9_000)}</style>"),
            // Desktop Skia had not finished the first one after 90 seconds.
            "a dashed line copied by copies" to svg(
                "<g id='a'>${"<path d='M0 0${"L32 32L0 0".repeat(10)}' stroke='#000' stroke-dasharray='.001'/>".repeat(50)}</g>" +
                    "<g id='b'>${"<use href='#a'/>".repeat(60)}</g>" + "<use href='#b'/>".repeat(31),
            ),
            "a long path" to svg("<path stroke='#000' stroke-width='20' d='M0 0${"L1 32L32 1".repeat(4_000)}'/>"),
            "many selectors for many declarations" to svg("<style>${"a,".repeat(20_000)}a{${"x:y;".repeat(4_000)}}</style>$rect"),
            "layers within layers" to svg("<g opacity='.9'>".repeat(40) + rect + "</g>".repeat(40)),
            "a long transform" to svg("<g id='a' transform='${"rotate(1)".repeat(3_000)}'>$rect</g>" + "<use href='#a'/>".repeat(1_000)),
            "a transform read by a thousand copies" to svg("<g id='a' transform='${"rotate(1)".repeat(2_000)}'>$rect</g>" + "<use href='#a'/>".repeat(1_000)),
            "a room read by a thousand copies" to svg("<svg id='a' viewBox='${"1 ".repeat(9_900)}'>$rect</svg>" + "<use href='#a'/>".repeat(1_000)),
            "words for points read by a thousand copies" to svg("<polygon id='a' points='${"x".repeat(19_000)}'/>" + "<use href='#a'/>".repeat(1_000) + rect),
            "a clip many times" to svg("<clipPath id='c'><path d='M0 0h32v32H0z'/></clipPath>" + "<g clip-path='url(#c)'>$rect</g>".repeat(500)),
        ).forEach { (what, file) ->
            var picture: PixelMap? = null
            val time = measureTime { picture = drawn(file) }
            inTime(what, time)
            assertTrue(picture == null || picture!!.buffer.all { it == 0 }, "$what is not drawn")
        }
    }

    /** As work and not as time: a Mac that is busy takes three times as long. */
    @Test
    fun aLongRowOfNumbersIsReadAFewTimesOnly() {
        mapOf<String, (SvgMeter) -> Unit>(
            "a transform" to { Matrix.read("rotate(1)".repeat(2_000), it) },
            "a room or points" to { numbers("1 ".repeat(9_000), it) },
            "a length" to { length("0".repeat(18_000), 1.0, 1.0, it) },
        ).forEach { (what, read) ->
            val meter = SvgMeter()
            read(meter)
            assertFailsWith<TooMuch>(what) { repeat(15) { read(meter) } }
        }
    }

    /** Skia draws a curve in as many steps as it is long. Thirty of them, this large, once took 48 seconds and 2.5 GB. */
    @Test
    fun aSmallFileOfAVastDrawingIsRefusedInTime() {
        val random = Random(1)
        fun curves(size: Double) = "<path fill='none' stroke='#f00' stroke-width='${size / 32}' d='M0 0" +
            (0 until 30).joinToString("") { "S" + (0 until 4).joinToString(" ") { "${random.nextDouble() * size}" } } + "'/>"
        val usual = curves(32.0)
        assertNotNull(drawn(svg(usual)), "as large as the picture")
        assertNotNull(drawn(svg("<g transform='translate(-9000 -5000)'><g transform='matrix(1 0 0 1 9000 5000)'>$usual</g></g>")), "moved away and back")
        mapOf(
            "enlarged" to svg("<g transform='scale(1e6)'>$usual</g>"),
            "enlarged in steps" to svg("<g transform='scale(9)'>".repeat(6) + usual + "</g>".repeat(6)),
            "enlarged by a copy" to svg("<g id='a' transform='scale(9)'>$usual</g><g transform='scale(9)'><use href='#a' transform='rotate(9) scale(90)'/></g>"),
            "enlarged beyond all numbers and back" to svg("<g transform='scale(1e8)'>".repeat(6) + "<g transform='scale(1e-8)'>".repeat(6) + usual + "</g>".repeat(12)),
            "a tiny box" to svg(usual, "viewBox='0 0 .00001 .00001'"),
            "a tiny box within" to svg("<svg viewBox='0 0 .00001 .00001'>$usual</svg>"),
            "a tiny box of a symbol" to svg("<symbol id='a' viewBox='0 0 .00001 .00001'>$usual</symbol><use href='#a' width='32' height='32'/>"),
            "vast numbers" to svg(curves(1e8)),
            "vast words" to svg("<text font-size='1e6'>S</text>"),
            "a vast line" to svg("<path stroke='#000' stroke-width='1e6' d='M0 0L9 9'/>"),
            "in a pattern" to svg("<pattern id='p' width='8' height='8' patternUnits='userSpaceOnUse' patternTransform='scale(1e5)'>$usual</pattern><rect width='32' height='32' fill='url(#p)'/>"),
            "in a clip" to svg("<clipPath id='c' transform='scale(1e5)'>$usual</clipPath><g clip-path='url(#c)'>$rect</g>"),
        ).forEach { (what, file) ->
            var picture: PixelMap? = null
            val time = measureTime { picture = drawn(file) }
            inTime(what, time)
            assertNull(picture, what)
        }
    }

    @Test
    fun whatTheAppDrewWhenItEndedIsNotTriedAgain() {
        val folder = "${NSTemporaryDirectory()}svg-notes-${NSUUID().UUIDString}"
        val files = NSFileManager.defaultManager
        fun notes() = files.contentsOfDirectoryAtPath(folder, null).orEmpty().map { it.toString() }
        val before = SvgNotes.ofApp
        try {
            val one = svg(rect)
            val other = svg(rect + rect)
            val running = SvgNotes(folder)
            var during = emptyList<String>()
            running.during(one) { running.during(one) { during = notes() } }
            assertEquals(2, during.size, "a note for each thread that draws it")
            assertEquals(emptyList(), notes(), "and none after")

            // The app ends while it draws: the notes stay.
            during.forEach { files.createFileAtPath("$folder/$it", contents = null, attributes = null) }
            SvgNotes.ofApp = SvgNotes(folder)
            assertNotNull(readSvg(one)?.draw(96, 96), "the app can end at any time, so one end is no proof")
            assertEquals(during.sorted(), notes().sorted(), "but it stays noted")

            SvgNotes.ofApp.during(one) { during = notes() }
            during.forEach { files.createFileAtPath("$folder/$it", contents = null, attributes = null) }
            SvgNotes.ofApp = SvgNotes(folder)
            assertNull(readSvg(one), "after the second end it is given up")
            assertNotNull(readSvg(one, bundled = true)?.draw(96, 96), "a file of the app itself")
            assertNotNull(readSvg(other)?.draw(96, 96), "another one")
            assertEquals(during.sorted(), notes().sorted(), "it stays noted, and nothing else does")
        } finally {
            SvgNotes.ofApp = before
            files.removeItemAtPath(folder, null)
        }
    }

    /** A picture in a reply can be longer than an icon, so it gets further. */
    @Test
    fun aLongPictureIsRefusedInTime() {
        mapOf(
            "words that each repeat a long attribute" to "<text><tspan data-x='${"x".repeat(1_000_000)}'>" + "a<tspan/>".repeat(60_000) + "</tspan></text>",
            "words that each repeat a long family" to "<text><tspan font-family='${"x".repeat(100_000)}' fill='#ff6600'>" + "a<tspan/>".repeat(2_000) + "</tspan></text>",
            "selectors for declarations" to "<style>${"a,".repeat(500_000)}a{${"x:y;".repeat(166_000)}}</style>$rect",
            "selectors for what a shape can say" to "<style>${"g,".repeat(5_000)}rect{${"fill:#000;".repeat(5_000)}}</style>" + rect.repeat(1_000),
            "a line of two hundred thousand letters" to "<text y='9'>${"M".repeat(200_000)}</text>",
        ).forEach { (what, body) ->
            var svg: Svg? = null
            val time = measureTime { svg = readSvg(svg(body)) }
            inTime(what, time)
            assertNull(svg, what)
        }
    }

    @Test
    fun aClipCutsAsTheShapesInIt() {
        fun at(clip: String, use: String = "<g clip-path='url(#c)'>$rect</g>") = assertNotNull(drawn(svg("$clip$use")), clip)
        fun check(picture: PixelMap, inside: Pair<Int, Int>, outside: Pair<Int, Int>, about: String) {
            assertColor(orange, picture[inside.first, inside.second], "in $about")
            assertEquals(0f, picture[outside.first, outside.second].alpha, "out of $about")
        }
        check(at("<clipPath id='c'><rect width='16' height='32' fill='none' opacity='0'/></clipPath>"), 24 to 48, 72 to 48, "a shape, whatever its paint")
        check(at("<clipPath id='c'><path clip-rule='evenodd' d='M0 0h32v32H0zM8 8h16v16H8z'/></clipPath>"), 6 to 48, 48 to 48, "a ring")
        check(at("<clipPath id='c' clipPathUnits='objectBoundingBox'><rect width='.5' height='1'/></clipPath>"), 24 to 48, 72 to 48, "half of the box")
        val both = "<clipPath id='c'><rect width='16' height='32'/></clipPath><mask id='m'><rect width='32' height='16' fill='#fff'/></mask>"
        val picture = at(both, "<g clip-path='url(#c)' mask='url(#m)'>$rect</g>")
        check(picture, 24 to 24, 72 to 24, "the clip beside a mask")
        check(picture, 24 to 24, 24 to 72, "the mask beside a clip")
    }

    @Test
    fun whatIsSlowOnAndroidEndsHere() {
        mapOf(
            "a pattern of a thousand billion steps" to svg("<pattern id='p' width='.00001' height='.00001' patternUnits='userSpaceOnUse'>$rect</pattern><rect width='32' height='32' fill='url(#p)'/>"),
            "a pattern whose steps are too small to add up" to
                svg("<pattern id='p' x='1e8' width='1' height='1' patternUnits='userSpaceOnUse'>$rect</pattern><rect x='1e8' width='1e6' height='32' fill='url(#p)'/>", "viewBox='100000000 0 32 32'"),
            "thirty thousand classes in a row" to svg("<style>${".a".repeat(30_000)}{fill:#000}</style>$rect"),
            "thirty thousand names in a row" to svg("<style>${"a#b".repeat(20_000)}{fill:#000}</style>$rect"),
            "a long rule for many tags" to svg("<style>rect{font-family:${"a".repeat(30_000)}}</style>" + "<rect width='9' height='9'/>".repeat(400)),
            "comments that never end" to svg("<style>${"/*".repeat(30_000)}</style>$rect"),
            "a rule that fits in every way but the last" to svg("<style>a ${"g ".repeat(20)}rect{fill:#000}</style>" + "<g>".repeat(40) + rect + "</g>".repeat(40)),
        ).forEach { (what, file) ->
            val time = measureTime { drawn(file) }
            inTime(what, time)
        }
    }

    @Test
    fun anSvgAsAPictureKeepsItsShape() {
        val picture = assertNotNull(decodePicture(svg(rect, "width='200' height='100' viewBox='0 0 32 16'").encodeToByteArray(), 64))
        assertEquals(64 to 32, picture.width to picture.height)
        assertNull(decodePicture("words".encodeToByteArray(), 64))
    }

    @Test
    fun wordsAreDrawnWhereTheyStand() {
        fun ink(body: String): List<Int> {
            val picture = assertNotNull(drawn(svg(body, "viewBox='0 0 96 96'")), body)
            return (0 until 96).filter { x -> (0 until 96).any { y -> picture[x, y].alpha > 0.5f } }
        }
        val word = ink("<text x='40' y='60' font-size='20'>HH</text>")
        assertTrue(word.first() in 40..43 && word.last() in 60..72, "from 40 on: $word")
        val middle = ink("<g text-anchor='middle' font-size='20'><text x='40' y='60'>HH</text></g>")
        assertTrue(abs(40 - (middle.first() + middle.last()) / 2) <= 1, "round 40: $middle")
        val end = ink("<style>text{text-anchor:end;font-size:20px}</style><text x='40' y='60'><tspan>H</tspan><tspan font-weight='bold'>H</tspan></text>")
        assertTrue(end.last() in 36..40, "up to 40: $end")
        assertTrue(ink("<text x='4' y='60' font-size='20'>\u6F22</text>").isNotEmpty(), "a sign of another font")
        val small = assertNotNull(drawn(svg("<text x='4' y='60' font-size='20' fill='#ff6600'>\u2588<tspan x='50' dy='1em'>\u2588</tspan></text>", "viewBox='0 0 96 96'")))
        assertColor(orange, small[8, 55], "the first line")
        assertColor(orange, small[54, 75], "one line down")
    }

    /** Every bundled logo, as `AgentLogosTest` checks them on Android. */
    @Test
    fun everyLogoFillsItsTile() {
        val sources = checkNotNull(NSProcessInfo.processInfo.environment["TROUPE_DESIGN_FILES"]) { "no TROUPE_DESIGN_FILES" }
        AppFiles.assets = "$sources/assets"
        val manifest = checkNotNull(bundledAssets().text("agent-icons/acp/manifest.json"))
        val ids = Regex("\"id\":\\s*\"([^\"]+)\"").findAll(manifest).map { it.groupValues[1] }.toList()
        assertTrue(ids.size > 40, "${ids.size} logos")
        val catalog = AgentLogoCatalog.get(bundledAssets())
        val files = Regex("\"file\":\\s*\"([^\"]+)\"").findAll(manifest).map { it.groupValues[1] }.toList()
        assertEquals(emptyList(), files.filter { readSvg(checkNotNull(bundledAssets().text("agent-icons/acp/$it"))) == null }, "refused")
        val small = ids.flatMap { id -> listOf(true, false).map { id to it } }.filter { (id, dark) ->
            val (text, brand) = checkNotNull(catalog.resolve(AgentLogoSpec(id))) { id }
            val picture = readSvg(paint(text, brand, dark, Color.White))?.draw(96, 96)
            picture == null || picture.longSide() < 45
        }
        assertEquals(emptyList(), small)
    }

    @Test
    fun aGradientBrandColoursEveryPath() {
        val brand = AgentBrand("#000000", "#000000", "#ff0000" to "#0000ff", "#ff0000" to "#0000ff")
        val text = paint("<svg viewBox='0 0 24 24'><path fill='currentColor' d='M0 0h24v24H0z'/></svg>", brand, dark = true, tint = Color.White)
        val picture = assertNotNull(readSvg(text)?.draw(96, 96)).toPixelMap()
        assertTrue(picture[2, 93].red > 0.9f && picture[2, 93].blue < 0.1f, "red at the bottom left: ${picture[2, 93]}")
        assertTrue(picture[93, 2].blue > 0.9f && picture[93, 2].red < 0.1f, "blue at the top right: ${picture[93, 2]}")
    }

    private fun ImageBitmap.longSide(): Int {
        val pixels = toPixelMap()
        val ink = (0 until width * height).filter { pixels[it % width, it / width].alpha > 0.16f }
        if (ink.isEmpty()) return 0
        return maxOf(ink.maxOf { it % width } - ink.minOf { it % width }, ink.maxOf { it / width } - ink.minOf { it / width })
    }
}
