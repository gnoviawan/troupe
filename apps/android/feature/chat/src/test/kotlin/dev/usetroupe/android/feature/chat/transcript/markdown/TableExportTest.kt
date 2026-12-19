package dev.usetroupe.android.feature.chat.transcript.markdown

import org.junit.Assert.assertEquals
import org.junit.Test

class TableExportTest {
    private val table = MdTable(
        alignments = listOf(MdAlign.Start, MdAlign.Center, MdAlign.End),
        header = listOf(listOf(MdText("a")), listOf(MdText("b")), listOf(MdText("c"))),
        rows = emptyList(),
        headerText = listOf("a", "b", "c"),
        rowText = listOf(
            listOf("1,2", "x\"y", "p|q"),
            listOf("tab\there", "line\nbreak", ""),
        ),
    )

    @Test
    fun markdownKeepsAlignmentAndEscapesPipes() {
        assertEquals(
            "| a | b | c |\n| --- | :---: | ---: |\n| 1,2 | x\"y | p\\|q |\n| tab\there | line break |  |",
            TableExport.markdown(table),
        )
    }

    @Test
    fun csvQuotesSpecialCells() {
        assertEquals(
            "a,b,c\n\"1,2\",\"x\"\"y\",p|q\ntab\there,\"line\nbreak\",",
            TableExport.csv(table),
        )
    }

    @Test
    fun tsvFlattensTabsAndNewlines() {
        assertEquals("a\tb\tc\n1,2\tx\"y\tp|q\ntab here\tline break\t", TableExport.tsv(table))
    }

    @Test
    fun parsedTableRoundTripsToMarkdown() {
        val source = "| File | Change |\n| --- | --- |\n| `src/auth.ts` | read + rotate token |"
        val parsed = parseMarkdown(source).single() as MdTable
        assertEquals(source, TableExport.markdown(parsed))
    }
}
