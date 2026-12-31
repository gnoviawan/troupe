package dev.usetroupe.android.feature.chat.transcript.cards

import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.feature.chat.transcript.markdown.MdAlign
import kotlinx.datetime.DayOfWeek
import kotlinx.datetime.LocalDate
import kotlinx.datetime.YearMonth
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** What controls read out of a program's props. */
class CardWordsAndPicksTest {
    private fun words(text: String) = CardValue.Text(text)

    @Test
    fun `a list takes bare words and values with a label`() {
        val option = CardElement("Option", mapOf("value" to words("id"), "label" to words("Indonesia"), "description" to words("Rupiah")))
        val options = CardValue.Items(listOf(words("Japan"), option, CardValue.Items(listOf(CardValue.Num(7.0))), CardValue.Null))
        assertEquals(
            listOf(Choice("Japan", "Japan"), Choice("id", "Indonesia", "Rupiah"), Choice("7", "7")),
            choices(CardElement("Select", mapOf("options" to options)), "options"),
        )
    }

    @Test
    fun `a slider stops on its steps and never past its ends`() {
        val range = SliderRange(min = 0.0, max = 10.0, step = 4.0)
        assertEquals(4.0, range.value(0.35f), 0.0)
        assertEquals(10.0, range.value(1f), 0.0)
        assertEquals(0f, range.place(-5.0))
        assertEquals(9, SliderRange(0.0, 100.0, 10.0).stops)
        assertEquals(0, SliderRange(0.0, 1_000_000.0, 1.0).stops)
    }

    @Test
    fun `a timer reads as minutes and as hours when it is long`() {
        assertEquals("1:30", clockText(90.0))
        assertEquals("0:05", clockText(5.0))
        assertEquals("1:01:40", clockText(3700.0))
        assertEquals("0:00", clockText(-3.0))
    }

    @Test
    fun `a month starts on the first day of the reader's week`() {
        val sunday = weeksOf(YearMonth(2026, 12), DayOfWeek.SUNDAY)
        assertEquals(listOf(null, null) + (1..5).map { LocalDate(2026, 12, it) }, sunday.first())
        val monday = weeksOf(YearMonth(2026, 12), DayOfWeek.MONDAY)
        assertEquals(LocalDate(2026, 12, 6), monday.first().last())
        assertEquals((1..31).map { LocalDate(2026, 12, it) }, monday.flatten().filterNotNull())
        assertTrue(monday.all { it.size == 7 })
    }

    @Test
    fun `only a whole date is a day`() {
        assertEquals(LocalDate(2026, 2, 28), dayOf(" 2026-02-28 "))
        assertNull(dayOf("2026-02-30"))
        assertNull(dayOf("next week"))
    }

    @Test
    fun `a video is found in every form of its address`() {
        listOf(
            "dQw4w9WgXcQ",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=4",
            "https://youtu.be/dQw4w9WgXcQ?si=1",
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ",
            "youtube.com/shorts/dQw4w9WgXcQ",
        ).forEach { assertEquals(it, "dQw4w9WgXcQ", videoId(it)) }
        listOf("", "https://example.com/watch?v=dQw4w9WgXcQ", "https://youtube.com/@someone").forEach { assertNull(it, videoId(it)) }
    }

    @Test
    fun `a column of numbers ends on one line and what is copied has every cell`() {
        val table = tableOf(listOf("Item", "Price"), listOf(listOf(words("Tea"), CardValue.Num(4.5)), listOf(words("Rice"))))
        assertEquals(listOf(MdAlign.Start, MdAlign.Start), table.alignments)
        assertEquals(listOf(listOf("Tea", "4.5"), listOf("Rice", "")), table.rowText)
        assertEquals(MdAlign.End, tableOf(listOf("Price"), listOf(listOf(CardValue.Num(1.0)))).alignments.single())
    }

    @Test
    fun `an icon is found however it is written and an unknown one still draws`() {
        assertSame(cardIcon("arrow-right"), cardIcon("ArrowRight"))
        assertSame(cardIcon("arrow-right"), cardIcon("arrow_right"))
        assertSame(TroupeIcons.CircleDot, cardIcon("no-such-icon"))
        assertNotNull(cardIcon("check"))
        assertNull(cardIcon(""))
    }
}
