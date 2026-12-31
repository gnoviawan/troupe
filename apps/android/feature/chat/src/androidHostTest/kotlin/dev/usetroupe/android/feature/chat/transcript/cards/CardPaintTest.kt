package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CardPaintTest {
    @Test
    fun `a program's CSS colours are read`() {
        val orange = Color(0xffff6600)
        assertEquals(orange, cssColor("#f60"))
        assertEquals(orange, cssColor("#FF6600"))
        assertEquals(orange, cssColor("rgb(255, 102, 0)"))
        assertEquals(orange.copy(alpha = 0.5f).alpha, cssColor("rgb(255 102 0 / 50%)")!!.alpha, 0.01f)
        assertEquals(Color(0xff663399), cssColor("RebeccaPurple"))
        assertEquals(Color.Red, cssColor("hsl(0, 100%, 50%)"))
        assertEquals(Color.Transparent, cssColor("transparent"))
    }

    @Test
    fun `what is not a colour is left out`() {
        listOf("", "#12", "#gggggg", "rgb(1, 2)", "url(x)", "bluish").forEach { assertNull(it, cssColor(it)) }
    }

    @Test
    fun `text in a program's colour reads on the card in both themes`() {
        listOf(Color(0xff1c1c1e), Color.White).forEach { ground ->
            listOf("yellow", "navy", "#777", "white", "black").forEach { name ->
                assertTrue("$name on $ground", contrast(cssColor(name)!!.readableOn(ground), ground) >= 4.5f)
            }
        }
    }

    @Test
    fun `text on a box of any colour reads`() {
        val around = CardInk(Color.White, Color(0xffa0a0a0), Color(0xff1c1c1e))
        listOf("white", "yellow", "navy", "crimson", "#808080").forEach { name ->
            val ink = around.on(cssColor(name)!!)
            assertTrue("$name fore", contrast(ink.fore, ink.ground) >= 4.5f)
            assertTrue("$name quiet", contrast(ink.quiet, ink.ground) >= 3f)
        }
    }

    @Test
    fun `a width is a size or a share of the room`() {
        fun box(width: CardValue) = CardElement("Box", mapOf("width" to width)).length("width")
        assertEquals(CardLength.Fixed(120.dp), box(CardValue.Num(120.0)))
        assertEquals(CardLength.Fixed(120.dp), box(CardValue.Text("120px")))
        assertEquals(CardLength.Fixed(32.dp), box(CardValue.Text("2rem")))
        assertEquals(CardLength.Share(0.5f), box(CardValue.Text("50%")))
        assertNull(box(CardValue.Text("calc(100% - 2px)")))
    }
}
