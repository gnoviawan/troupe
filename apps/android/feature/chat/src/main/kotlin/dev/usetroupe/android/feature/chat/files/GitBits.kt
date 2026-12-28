package dev.usetroupe.android.feature.chat.files

import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTypography
import dev.usetroupe.android.feature.chat.work.ChangedFileStatus

/**
 * The Files and Git screens' text roles beyond the 15sp floor, from the approved phone mockup
 * (the same sizes the shell screens use). Built once, not per recomposition.
 */
internal object GitText {
    private val base = TroupeTypography.Default
    val rowTitle: TextStyle = base.row.copy(fontSize = 15.sp, lineHeight = 21.sp, fontWeight = FontWeight.Medium)
    val meta: TextStyle = base.row.copy(fontSize = 13.sp, lineHeight = 18.sp)
    val pill: TextStyle = base.row.copy(fontSize = 12.sp, lineHeight = 16.sp, fontWeight = FontWeight.Medium)
    val codeRow: TextStyle = base.code.copy(fontSize = 13.sp, lineHeight = 20.sp)
    val lineNumber: TextStyle = base.code.copy(fontSize = 11.sp, lineHeight = 20.sp)
}

/** A changed file's status word ink: added green, deleted red, any other change `diff-modified`. */
@Composable
internal fun statusInk(status: ChangedFileStatus): Color {
    val colors = TroupeTheme.colors
    return when (status) {
        ChangedFileStatus.Added, ChangedFileStatus.Untracked -> colors.diffAddedForeground
        ChangedFileStatus.Deleted -> colors.destructive
        ChangedFileStatus.Modified, ChangedFileStatus.Renamed, ChangedFileStatus.Staged -> colors.diffModified
    }
}

/** "Modified · src/settings": the word in its colour. */
@Composable
internal fun statusFirst(status: ChangedFileStatus, folder: String): AnnotatedString {
    val ink = statusInk(status)
    return buildAnnotatedString {
        withStyle(SpanStyle(color = ink)) { append(status.label) }
        append(" · $folder")
    }
}

/** The folder a row shows; a file at the top of the checkout reads "repo root". */
internal fun folderLabel(dir: String): String = dir.ifEmpty { "repo root" }

/**
 * [text] with every occurrence of [query] marked in [mark]: case-insensitive unless [matchCase].
 * A neutral shade, never a hue, so it reads the same next to diff colours.
 */
internal fun markMatches(text: String, query: String, matchCase: Boolean, mark: SpanStyle): AnnotatedString {
    if (query.isEmpty()) return AnnotatedString(text)
    return buildAnnotatedString {
        var start = 0
        while (start < text.length) {
            val hit = text.indexOf(query, start, ignoreCase = !matchCase)
            if (hit < 0) break
            append(text, start, hit)
            withStyle(mark) { append(text, hit, hit + query.length) }
            start = hit + query.length
        }
        if (start < text.length) append(text, start, text.length)
    }
}

/** `.f-hl`: the matched part, in the foreground on the neutral search shade, semibold. */
@Composable
internal fun matchMark(): SpanStyle {
    val colors = TroupeTheme.colors
    return SpanStyle(color = colors.foreground, background = colors.searchMatch, fontWeight = FontWeight.SemiBold)
}
