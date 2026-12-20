package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.graphics.vector.group
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.keycap
import dev.usetroupe.android.core.design.troupeShadow
import kotlinx.coroutines.delay

/**
 * A get-connected screen: an optional 56dp top bar, a scrolling body at least as tall as the space
 * left (so `Modifier.weight` spacers in [content] centre or push its parts), and a footer pinned
 * under it. The safe-drawing insets include the keyboard, so the footer rides above the IME.
 */
@Composable
internal fun ConnectScaffold(
    modifier: Modifier = Modifier,
    topBar: (@Composable RowScope.() -> Unit)? = null,
    footer: (@Composable ColumnScope.() -> Unit)? = null,
    contentPadding: PaddingValues = PaddingValues(horizontal = 20.dp),
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(
        modifier
            .fillMaxSize()
            .background(TroupeTheme.colors.background)
            .windowInsetsPadding(WindowInsets.safeDrawing),
    ) {
        if (topBar != null) {
            Row(
                Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                content = topBar,
            )
        }
        BoxWithConstraints(Modifier.fillMaxWidth().weight(1f)) {
            val minHeight = maxHeight
            Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
                Column(
                    Modifier.fillMaxWidth().heightIn(min = minHeight).padding(contentPadding),
                    content = content,
                )
            }
        }
        if (footer != null) {
            Column(
                Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 12.dp, bottom = 16.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
                content = footer,
            )
        }
    }
}

/** The top bar's back arrow, a 48dp target. */
@Composable
internal fun ConnectBackButton(onClick: () -> Unit) {
    TroupeIconButton(
        icon = TroupeIcons.ArrowLeft,
        contentDescription = ConnectCopy.BACK,
        onClick = onClick,
        size = 48.dp,
        iconSize = 20.dp,
    )
}

/** The top bar's title after the back arrow (16/24 medium). */
@Composable
internal fun RowScope.ConnectTopBarTitle(text: String) {
    Text(
        text = text,
        style = TroupeTheme.typography.sheetTitle,
        color = TroupeTheme.colors.foreground,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier.weight(1f).padding(start = 8.dp).semantics { heading() },
    )
}

/** The flow's three title sizes: the welcome hero, the page title, and a screen title. */
internal enum class TitleSize { Hero, Page, Screen }

@Composable
internal fun ConnectHeading(
    text: String,
    size: TitleSize,
    modifier: Modifier = Modifier,
    textAlign: TextAlign = TextAlign.Start,
) {
    val base = TroupeTheme.typography.hero.copy(fontWeight = FontWeight.SemiBold)
    val style = when (size) {
        TitleSize.Hero -> base.copy(fontSize = 26.sp, lineHeight = 32.sp, letterSpacing = (-0.4).sp)
        TitleSize.Page -> base.copy(fontSize = 28.sp, lineHeight = 34.sp, letterSpacing = (-0.4).sp)
        TitleSize.Screen -> base.copy(letterSpacing = (-0.3).sp)
    }
    Text(
        text = text,
        style = style,
        color = TroupeTheme.colors.foreground,
        textAlign = textAlign,
        modifier = modifier.semantics { heading() },
    )
}

/** Body copy under a title: 15/22 muted. */
@Composable
internal fun ConnectBody(text: String, modifier: Modifier = Modifier, textAlign: TextAlign = TextAlign.Start) {
    Text(
        text = emphasized(text),
        style = connectBodyStyle(),
        color = TroupeTheme.colors.mutedForeground,
        textAlign = textAlign,
        modifier = modifier,
    )
}

/** A small muted label above a group ("How it works", "On Studio"). */
@Composable
internal fun ConnectLabel(text: String, modifier: Modifier = Modifier, heading: Boolean = false) {
    Text(
        text = text,
        style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium),
        color = TroupeTheme.colors.mutedForeground,
        modifier = if (heading) modifier.semantics { heading() } else modifier,
    )
}

@Composable
internal fun connectBodyStyle(): TextStyle = TroupeTheme.typography.body.copy(lineHeight = 22.sp)

/** [text] with every `**…**` run in the foreground ink at medium weight. */
@Composable
internal fun emphasized(text: String): AnnotatedString {
    val strong = SpanStyle(fontWeight = FontWeight.Medium, color = TroupeTheme.colors.foreground)
    return remember(text, strong) {
        buildAnnotatedString {
            text.split("**").forEachIndexed { index, part ->
                if (index % 2 == 1) withStyle(strong) { append(part) } else append(part)
            }
        }
    }
}

/** One numbered step: a 24dp keycap number, then [content] (a line, or a line and a command). */
@Composable
internal fun StepRow(number: Int, modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    val colors = TroupeTheme.colors
    Row(modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Box(Modifier.size(24.dp).keycap(TroupeRadii.Full), contentAlignment = Alignment.Center) {
            Text(
                text = number.toString(),
                style = TroupeTheme.typography.caption.copy(fontSize = 12.sp, lineHeight = 12.sp, fontWeight = FontWeight.SemiBold),
                color = colors.secondaryForeground,
            )
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp), content = content)
    }
}

/** A step's line, 15/22 foreground, with `**…**` emphasis. */
@Composable
internal fun StepText(text: String) {
    Text(text = emphasized(text), style = connectBodyStyle(), color = TroupeTheme.colors.foreground)
}

/** Numbered steps, 12dp apart. */
@Composable
internal fun StepList(steps: List<String>, modifier: Modifier = Modifier, spacing: Dp = 12.dp) {
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(spacing)) {
        steps.forEachIndexed { index, step -> StepRow(index + 1) { StepText(step) } }
    }
}

/**
 * A command or link in mono on the muted fill, with one trailing 48dp icon action. With
 * [confirmCopy] the icon turns into a check for two seconds after a tap (a copy is never toasted).
 */
@Composable
internal fun CommandRow(
    text: String,
    icon: ImageVector,
    actionLabel: String,
    onAction: () -> Unit,
    modifier: Modifier = Modifier,
    confirmCopy: Boolean = false,
) {
    val colors = TroupeTheme.colors
    var copied by remember { mutableStateOf(false) }
    LaunchedEffect(copied) {
        if (copied) {
            delay(2_000)
            copied = false
        }
    }
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .clip(TroupeRadii.XlShape)
            .background(colors.muted)
            .padding(start = 12.dp, end = 2.dp, top = 2.dp, bottom = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(
            text = text,
            style = TroupeTheme.typography.code,
            color = colors.secondaryForeground,
            modifier = Modifier.weight(1f).padding(vertical = 8.dp),
        )
        TroupeIconButton(
            icon = if (copied) TroupeIcons.Check else icon,
            contentDescription = if (copied) ConnectCopy.COPIED else actionLabel,
            onClick = {
                onAction()
                if (confirmCopy) copied = true
            },
            size = 48.dp,
            iconSize = 20.dp,
            tint = colors.secondaryForeground,
        )
    }
}

/** The live "Watching @gn for a new computer…" line: a muted spinner and muted words. */
@Composable
internal fun WatchingRow(text: String, modifier: Modifier = Modifier) {
    Row(
        modifier,
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        TroupeSpinner(size = 16.dp)
        Text(text, style = TroupeTheme.typography.body, color = TroupeTheme.colors.mutedForeground)
    }
}

/** A 56dp raised icon tile; [check] adds the green connected badge at the bottom right. */
@Composable
internal fun IconTile(icon: ImageVector, modifier: Modifier = Modifier, check: Boolean = false) {
    val colors = TroupeTheme.colors
    Box(modifier.size(56.dp)) {
        Box(
            Modifier
                .size(56.dp)
                .troupeShadow(TroupeTheme.shadows.control, TroupeRadii.XxlShape, fill = colors.secondary),
            contentAlignment = Alignment.Center,
        ) {
            Icon(icon, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(26.dp))
        }
        if (check) {
            Box(
                Modifier
                    .align(Alignment.BottomEnd)
                    .offset(x = 9.dp, y = 9.dp)
                    .size(28.dp)
                    .background(colors.background, TroupeRadii.Full),
                contentAlignment = Alignment.Center,
            ) {
                Box(Modifier.size(22.dp).background(colors.success, TroupeRadii.Full), contentAlignment = Alignment.Center) {
                    Icon(TroupeIcons.Check, contentDescription = null, tint = Color.White, modifier = Modifier.size(14.dp))
                }
            }
        }
    }
}

/**
 * The strip tones: [Muted] for offline and waiting, [Connection] for the remote link while it
 * reconnects, [Warning] only when the user has to act (pairing again).
 */
internal enum class StripTone { Muted, Connection, Warning }

/** A rounded banner in one status tone: tint fill and a soft edge, never a coloured side bar. */
@Composable
internal fun ConnectStrip(
    tone: StripTone,
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    val colors = TroupeTheme.colors
    val shape = TroupeRadii.XxlShape
    val (fill, edge) = when (tone) {
        StripTone.Muted -> colors.card to colors.border
        StripTone.Connection -> colors.connection.copy(alpha = 0.15f) to colors.connection.copy(alpha = 0.3f)
        StripTone.Warning -> colors.warning.copy(alpha = 0.1f) to colors.warning.copy(alpha = 0.3f)
    }
    Column(
        modifier
            .fillMaxWidth()
            .clip(shape)
            .background(fill)
            .border(TroupeHairline.Regular, edge, shape)
            .padding(start = 14.dp, end = 12.dp, top = 12.dp, bottom = 10.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
        content = content,
    )
}

/** The account avatar: the login's initials on a round keycap, or a person glyph when unknown. */
@Composable
internal fun Avatar(login: String?, size: Dp, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val initials = ConnectCopy.initials(login)
    Box(modifier.size(size).keycap(TroupeRadii.Full), contentAlignment = Alignment.Center) {
        if (initials.isEmpty()) {
            Icon(TroupeIcons.User, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(size / 2))
        } else {
            Text(
                text = initials,
                style = TroupeTheme.typography.caption.copy(
                    fontSize = if (size < 32.dp) 11.sp else 13.sp,
                    lineHeight = if (size < 32.dp) 11.sp else 13.sp,
                    fontWeight = FontWeight.SemiBold,
                ),
                color = colors.foreground,
                maxLines = 1,
            )
        }
    }
}

/** The Troupe mark (`components/TermulMark.tsx`), drawn in [tint]. */
@Composable
internal fun TroupeMarkIcon(size: Dp, modifier: Modifier = Modifier, tint: Color = TroupeTheme.colors.foreground) {
    Icon(TroupeMarkVector, contentDescription = "Troupe", tint = tint, modifier = modifier.size(size))
}

private const val MARK_PATH_A =
    "M272.622,302.62L251.873,302.62C254.474,302.62 256.699,300.753 257.148,298.192L288.639,157.389L248.668,157.389" +
        "L216.975,296.321C216.918,296.642 216.89,296.96 216.89,297.273C216.89,296.96 216.918,296.642 216.975,296.321" +
        "L248.668,157.389L354.887,157.389C358.216,157.389 360.739,160.394 360.163,163.673L353.504,201.53" +
        "C353.053,204.091 350.829,205.959 348.228,205.959L300.845,205.959L277.898,298.192" +
        "C277.448,300.753 275.223,302.62 272.622,302.62Z"

private const val MARK_PATH_B =
    "M146.496,133.765L139.837,171.622C139.261,174.901 141.784,177.907 145.113,177.907L190.062,177.907" +
        "L167.442,268.284C166.865,271.563 169.388,274.568 172.717,274.568L223.11,274.568" +
        "C225.71,274.568 227.935,272.701 228.385,270.14L258.769,135.621C259.346,132.342 256.824,129.337 253.494,129.337" +
        "L151.772,129.337C149.171,129.337 146.947,131.204 146.496,133.765Z"

/** The SVG's 569x507 viewBox with its nested `matrix` groups as translate/scale groups. */
private val TroupeMarkVector: ImageVector by lazy {
    ImageVector.Builder(name = "TroupeMark", defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 569f, viewportHeight = 569f)
        .apply {
            // Centre the 507-tall artwork in a square viewport.
            group(translationY = 31f) {
                group(translationX = -446.039965f, translationY = -826.589138f) {
                    group(scaleX = 2.924821f, scaleY = 2.924821f, translationX = 37.282287f, translationY = 448.301549f) {
                        group(translationX = -26.278515f) {
                            addPath(
                                pathData = PathParser().parsePathString(MARK_PATH_A).toNodes(),
                                pathFillType = PathFillType.EvenOdd,
                                fill = SolidColor(Color.Black),
                            )
                        }
                        addPath(
                            pathData = PathParser().parsePathString(MARK_PATH_B).toNodes(),
                            pathFillType = PathFillType.EvenOdd,
                            fill = SolidColor(Color.Black),
                        )
                    }
                }
            }
        }
        .build()
}
