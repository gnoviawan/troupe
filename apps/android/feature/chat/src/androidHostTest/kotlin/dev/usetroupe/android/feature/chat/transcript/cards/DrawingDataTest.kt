package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.ui.geometry.Offset
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs
import kotlin.math.hypot

/** The desktop's `shapes_tests.rs`, and the parts of SVG this app reads itself. */
class DrawingDataTest {
    private fun shape(name: String, vararg props: Pair<String, Any>) = CardElement(
        name,
        props.associate { (prop, value) ->
            prop to when (value) {
                is Number -> CardValue.Num(value.toDouble())
                is List<*> -> CardValue.Items(value.map { it as CardValue })
                else -> CardValue.Text(value.toString())
            }
        },
    )

    private fun move(x: Double, y: Double) = Piece.Move(Spot(x, y))

    private fun line(x: Double, y: Double) = Piece.Line(Spot(x, y))

    @Test
    fun `a path draws whole or not at all`() {
        assertEquals(listOf(move(1.0, 2.0), line(3.0, 4.0), Piece.Close), pathPieces("M1 2 L3,4z"))
        assertEquals("relative ones too", listOf(move(1.0, 2.0), line(4.0, 2.0)), pathPieces("m1 2 h3"))
        for (broken in listOf("M1 2 A18 18 0 0 1 24", "M1 2 L url(#a)", "hello", "L1 2", "M1", "M1 2 z 3 4", "")) {
            assertEquals(broken, emptyList<Piece>(), pathPieces(broken))
        }
    }

    @Test
    fun `numbers that touch and points without a letter are read`() {
        assertEquals(listOf(move(1.0, -2.5), line(0.5, 3.0)), pathPieces("M1-2.5.5 3"))
        assertEquals(listOf(move(1.0, 1.0), line(3.0, 1.0), line(3.0, 4.0)), pathPieces("m1 1 2 0v3"))
    }

    @Test
    fun `a smooth curve leaves the way the one before came in`() {
        val pieces = pathPieces("M0 0 C0 5 5 10 10 10 S20 5 20 0 Q25 0 25 5 T30 10")
        assertEquals(Piece.Cubic(Spot(15.0, 10.0), Spot(20.0, 5.0), Spot(20.0, 0.0)), pieces[2])
        assertEquals(Piece.Quad(Spot(25.0, 10.0), Spot(30.0, 10.0)), pieces[4])
    }

    @Test
    fun `an arc stays on its circle and takes the side its flags say`() {
        for ((flags, middle) in listOf("0 1" to Spot(10.0, -10.0), "0 0" to Spot(10.0, 10.0))) {
            val arc = pathPieces("M0 0 A10 10 0 $flags 20 0")
            val (first, last) = arc.filterIsInstance<Piece.Cubic>()
            assertTrue("$flags: ${first.to}", abs(first.to.x - middle.x) < 1e-6 && abs(first.to.y - middle.y) < 1e-6)
            assertEquals(Spot(20.0, 0.0), last.to)
        }
        val large = pathPieces("M0 0 A10 10 0 1 1 10 10").filterIsInstance<Piece.Cubic>()
        assertEquals("three quarters of a turn", 3, large.size)
        large.forEach { assertEquals(10.0, hypot(it.to.x - 10.0, it.to.y), 1e-6) }
        assertEquals("flags may touch what follows", 2, pathPieces("M0 0a10 10 0 0120 0").filterIsInstance<Piece.Cubic>().size)
    }

    @Test
    fun `points make a line or a closed shape`() {
        assertEquals(listOf(move(0.0, 0.0), line(10.0, 5.0)), points("0,0 10,5", closed = false))
        assertEquals(Piece.Close, points("0,0 10,5", closed = true).last())
        assertEquals(emptyList<Piece>(), points("", closed = true))
    }

    @Test
    fun `a transform goes from the inside out`() {
        val at = Placing.Still.copy(a = 2.0, d = 2.0) after placing("translate(10 0) rotate(90)")!!
        assertTrue("${at(Spot(5.0, 0.0))}", (at(Spot(5.0, 0.0)) - Offset(20f, 10f)).getDistance() < 1e-4)
        val round = placing("rotate(180, 10, 10)")!!
        assertTrue("${round(Spot(0.0, 0.0))}", (round(Spot(0.0, 0.0)) - Offset(20f, 20f)).getDistance() < 1e-4)
        assertNull(placing("rotate(url(#a))"))
        assertNull(placing("spin(90)"))
    }

    @Test
    fun `a view box fits as large as it can in the middle`() {
        val at = ViewBox.of("10 0 100 50")!!.fit(200.0, 200.0)
        assertEquals(Offset(0f, 50f), at(Spot(10.0, 0.0)))
        assertEquals(Offset(200f, 150f), at(Spot(110.0, 50.0)))
        assertNull(ViewBox.of("0 0 0 10"))
        assertNull(ViewBox.of("0 0 100"))
    }

    @Test
    fun `a group turns and fades what is inside it`() {
        val group = shape("G", "transform" to "rotate(45)", "opacity" to 0.5, "children" to listOf(shape("SvgText", "text" to "Up", "x" to 0, "y" to 0, "opacity" to 0.5)))
        val label = Marks(listOf(group)).all.single() as Mark.Label
        assertEquals(0.25f, label.opacity)
        assertEquals("the label turns with its group", 45.0, Math.toDegrees(kotlin.math.atan2(label.at.b, label.at.a)), 1e-6)
    }

    @Test
    fun `a shape without a colour is filled and a line is drawn`() {
        val (circle, line, edge) = Marks(
            listOf(shape("Circle", "r" to 5), shape("Line", "x2" to 5), shape("Rect", "width" to 5, "height" to 5, "stroke" to "chart1")),
        ).all.map { it as Mark.Shape }
        assertEquals("" to null, circle.fill to circle.stroke)
        assertEquals(null to "", line.fill to line.stroke)
        assertEquals(null to "chart1", edge.fill to edge.stroke)
    }

    @Test
    fun `a drawing with too many shapes says that it is cut`() {
        val marks = Marks(List(1200) { shape("Circle", "r" to 1) })
        assertEquals(1000, marks.all.size)
        assertTrue(marks.cut)
    }
}
