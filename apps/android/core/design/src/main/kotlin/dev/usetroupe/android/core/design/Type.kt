package dev.usetroupe.android.core.design

import androidx.compose.material3.Typography
import androidx.compose.runtime.Immutable
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.sp

/** Inter's stylistic set the PWA turns on for all UI text (`index.css:549-555`). */
const val INTER_FEATURES = "cv11, ss01, ss03, cv02"

/** [INTER_FEATURES] plus tabular figures, for counts and times that change. */
const val INTER_NUMERIC_FEATURES = "$INTER_FEATURES, tnum"

private val UI_WEIGHTS = listOf(FontWeight.Normal, FontWeight.Medium, FontWeight.SemiBold, FontWeight.Bold)

/**
 * Inter Variable (rsms/inter 4.1, OFL). The web build ships the wght-only cut, which sits at
 * Inter's default optical size; pin `opsz` to 14 so Android does not pick another one.
 */
val InterFamily: FontFamily = FontFamily(
    UI_WEIGHTS.flatMap { weight ->
        listOf(
            Font(
                R.font.inter_variable,
                weight = weight,
                style = FontStyle.Normal,
                variationSettings = FontVariation.Settings(
                    FontVariation.weight(weight.weight),
                    FontVariation.Setting("opsz", 14f),
                ),
            ),
            Font(
                R.font.inter_variable_italic,
                weight = weight,
                style = FontStyle.Italic,
                variationSettings = FontVariation.Settings(
                    FontVariation.weight(weight.weight),
                    FontVariation.Setting("opsz", 14f),
                ),
            ),
        )
    },
)

/** Paper Mono (wght 100-800, roman only, OFL), converted from the PWA's woff2. */
val PaperMonoFamily: FontFamily = FontFamily(
    UI_WEIGHTS.map { weight ->
        Font(
            R.font.paper_mono,
            weight = weight,
            variationSettings = FontVariation.Settings(FontVariation.weight(weight.weight)),
        )
    },
)

/** Web line boxes: no font padding, the leading split evenly above and below. */
private val WebLineHeight = LineHeightStyle(
    alignment = LineHeightStyle.Alignment.Center,
    trim = LineHeightStyle.Trim.None,
)

private fun inter(
    size: TextUnit,
    lineHeight: TextUnit,
    weight: FontWeight = FontWeight.Normal,
    features: String = INTER_FEATURES,
) = TextStyle(
    fontFamily = InterFamily,
    fontSize = size,
    lineHeight = lineHeight,
    fontWeight = weight,
    fontFeatureSettings = features,
    platformStyle = PlatformTextStyle(includeFontPadding = false),
    lineHeightStyle = WebLineHeight,
)

/**
 * The phone type roles. Sizes are the PHONE column of the spec: on a touch phone every web size
 * under 15px renders at 15px on a 24px line (`index.css:922-933`); explicit leadings win.
 */
@Immutable
data class TroupeTypography(
    /** Rows, menu items, meta: `text-xs` / `text-sm` on a phone, 15/24. */
    val row: TextStyle,
    /** Captions, timestamps, status words (`text-2xs`..`text-xs`), 15/24. Colour at the call site. */
    val caption: TextStyle,
    /** Body copy and dialog text, 15/24. */
    val body: TextStyle,
    /** `MobileSheet` title, 16/24 medium (`ui/mobile-sheet.tsx:300`). */
    val sheetTitle: TextStyle,
    /** Sheet row title, `text-[15px] leading-5`, 15/20. */
    val sheetRowTitle: TextStyle,
    /** Sheet row subtitle and group label, `text-sm leading-[18px]`, 15/18 on a phone. */
    val sheetRowSubtitle: TextStyle,
    /** Buttons, `text-sm font-medium`, 15/24 medium. */
    val button: TextStyle,
    /** Text fields on touch (`pointer-coarse:text-base`), 16/24. */
    val field: TextStyle,
    /** Dialog title, `text-lg font-semibold leading-none`, 18/18. */
    val dialogTitle: TextStyle,
    /** The start screen's display line, `text-hero` 22px. */
    val hero: TextStyle,
    /** Code, tool output, paths: Paper Mono 15/24. */
    val code: TextStyle,
    /** Counts and times that change: [row] with tabular figures. */
    val numeric: TextStyle,
    /** The title of a tab, 20/26 semibold. */
    val pageTitle: TextStyle,
    /** The title in a [PageHeader], 17/24 semibold. */
    val headerTitle: TextStyle,
    /** The title of a sheet with its words at the text edge, 18/24 semibold. */
    val sheetHeading: TextStyle,
    /** The question or title of a [RaisedCard], 16/22 semibold. [CardTitle] draws it with its mark. */
    val cardTitle: TextStyle,
    /** Line one of a list row, 15/21 medium; the row sets another weight for old and unread. */
    val listTitle: TextStyle,
    /** Line two of a row, and a row's value, 14/19. */
    val listSecond: TextStyle,
    /** Times, counts and the line under a page title, 13/18 with tabular figures. */
    val meta: TextStyle,
    /** A section label, 13/18 medium. */
    val sectionLabel: TextStyle,
    /** Segments and the small button, 14/20 medium. */
    val control: TextStyle,
    /** A command in a card: Paper Mono 13/19, always left to right. */
    val command: TextStyle,
) {
    companion object {
        val Default = TroupeTypography(
            row = inter(15.sp, 24.sp),
            caption = inter(15.sp, 24.sp),
            body = inter(15.sp, 24.sp),
            sheetTitle = inter(16.sp, 24.sp, FontWeight.Medium),
            sheetRowTitle = inter(15.sp, 20.sp),
            sheetRowSubtitle = inter(15.sp, 18.sp),
            button = inter(15.sp, 24.sp, FontWeight.Medium),
            field = inter(16.sp, 24.sp),
            dialogTitle = inter(18.sp, 18.sp, FontWeight.SemiBold),
            hero = inter(22.sp, 28.sp),
            code = TextStyle(
                fontFamily = PaperMonoFamily,
                fontSize = 15.sp,
                lineHeight = 24.sp,
                platformStyle = PlatformTextStyle(includeFontPadding = false),
                lineHeightStyle = WebLineHeight,
            ),
            numeric = inter(15.sp, 24.sp, features = INTER_NUMERIC_FEATURES),
            pageTitle = inter(20.sp, 26.sp, FontWeight.SemiBold).copy(letterSpacing = (-0.2).sp),
            headerTitle = inter(17.sp, 24.sp, FontWeight.SemiBold).copy(letterSpacing = (-0.1).sp),
            sheetHeading = inter(18.sp, 24.sp, FontWeight.SemiBold).copy(letterSpacing = (-0.1).sp),
            cardTitle = inter(16.sp, 22.sp, FontWeight.SemiBold),
            listTitle = inter(15.sp, 21.sp, FontWeight.Medium),
            listSecond = inter(14.sp, 19.sp),
            meta = inter(13.sp, 18.sp, features = INTER_NUMERIC_FEATURES),
            sectionLabel = inter(13.sp, 18.sp, FontWeight.Medium),
            control = inter(14.sp, 20.sp, FontWeight.Medium),
            command = TextStyle(
                fontFamily = PaperMonoFamily,
                fontSize = 13.sp,
                lineHeight = 19.sp,
                // Ligatures would hide what a command really says.
                fontFeatureSettings = "liga 0, calt 0",
                platformStyle = PlatformTextStyle(includeFontPadding = false),
                lineHeightStyle = WebLineHeight,
                textDirection = TextDirection.Ltr,
            ),
        )
    }
}

/** Material slots mapped onto the Troupe roles, for Material components and placeholders. */
internal fun TroupeTypography.toMaterial(): Typography = Typography(
    displaySmall = hero,
    headlineMedium = hero,
    headlineSmall = dialogTitle,
    titleLarge = dialogTitle,
    titleMedium = sheetTitle,
    titleSmall = sheetRowTitle,
    bodyLarge = field,
    bodyMedium = body,
    bodySmall = caption,
    labelLarge = button,
    labelMedium = row,
    labelSmall = caption,
)
