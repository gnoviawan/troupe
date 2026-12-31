package dev.usetroupe.android.feature.chat.transcript.highlight

import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration

/**
 * Role colours of the Troupe syntax theme: `TERMUL_DARK_SYNTAX` and `TERMUL_LIGHT_SYNTAX`
 * (`lib/themes/termul-syntax.ts`) resolved through `resolveSyntaxColors`
 * (`lib/themes/resolve-syntax.ts`). [plain] is the theme ink; the light theme sets no
 * `syntax-variable`, so its variable colour falls back to the ink #171717.
 */
@Immutable
data class SyntaxPalette(
    val plain: Color,
    val comment: Color,
    val keyword: Color,
    val constant: Color,
    val string: Color,
    val number: Color,
    val function: Color,
    val type: Color,
    val definition: Color,
    val property: Color,
    val tag: Color,
    val attribute: Color,
    val operator: Color,
    val punctuation: Color,
    val link: Color,
) {
    fun style(role: SyntaxRole): SpanStyle? = when (role) {
        SyntaxRole.Plain -> null
        SyntaxRole.Comment -> SpanStyle(color = comment, fontStyle = FontStyle.Italic)
        SyntaxRole.Keyword -> SpanStyle(color = keyword)
        SyntaxRole.Constant -> SpanStyle(color = constant)
        SyntaxRole.String -> SpanStyle(color = string)
        SyntaxRole.Number -> SpanStyle(color = number)
        SyntaxRole.Function -> SpanStyle(color = function)
        SyntaxRole.Type -> SpanStyle(color = type)
        SyntaxRole.Definition -> SpanStyle(color = definition)
        SyntaxRole.Property -> SpanStyle(color = property)
        SyntaxRole.Tag -> SpanStyle(color = tag)
        SyntaxRole.Attribute -> SpanStyle(color = attribute)
        SyntaxRole.Operator -> SpanStyle(color = operator)
        SyntaxRole.Punctuation -> SpanStyle(color = punctuation)
        // `heading` resolves to `syntax-type`, bold.
        SyntaxRole.Heading -> SpanStyle(color = type, fontWeight = FontWeight.Bold)
        SyntaxRole.Link -> SpanStyle(color = link, textDecoration = TextDecoration.Underline)
    }

    companion object {
        val Dark = SyntaxPalette(
            plain = Color(0xFFEDEDED),
            comment = Color(0xFF8F8F8F),
            keyword = Color(0xFFF75F8F),
            constant = Color(0xFF57C0E6),
            string = Color(0xFF62C073),
            number = Color(0xFF57C0E6),
            function = Color(0xFFBF7AF0),
            type = Color(0xFFBF7AF0),
            definition = Color(0xFF8F9FFF),
            property = Color(0xFFFF990A),
            tag = Color(0xFF0AC7B4),
            attribute = Color(0xFFFF990A),
            operator = Color(0xFFA1A1A1),
            punctuation = Color(0xFFA1A1A1),
            // `link` is `palette.primary` of the dark variant.
            link = Color(0xFFF75F8F),
        )

        val Light = SyntaxPalette(
            plain = Color(0xFF171717),
            comment = Color(0xFF6B6B6B),
            keyword = Color(0xFFC41562),
            constant = Color(0xFF007198),
            string = Color(0xFF107D32),
            number = Color(0xFF007198),
            function = Color(0xFF7820BC),
            type = Color(0xFF7820BC),
            definition = Color(0xFF414FD2),
            property = Color(0xFFA84E00),
            tag = Color(0xFF067A6E),
            attribute = Color(0xFFA84E00),
            operator = Color(0xFF4D4D4D),
            punctuation = Color(0xFF4D4D4D),
            link = Color(0xFFC41562),
        )
    }
}

/** [code] coloured by [SyntaxHighlighter] spans, or plain when [highlight] is false. */
fun highlightedCode(code: String, language: String?, palette: SyntaxPalette, highlight: Boolean): AnnotatedString {
    if (!highlight) return AnnotatedString(code)
    val spans = SyntaxHighlighter.highlight(code, language)
    if (spans.isEmpty()) return AnnotatedString(code)
    val builder = AnnotatedString.Builder(code)
    for (span in spans) {
        val style = palette.style(span.role) ?: continue
        builder.addStyle(style, span.start, span.end)
    }
    return builder.toAnnotatedString()
}
