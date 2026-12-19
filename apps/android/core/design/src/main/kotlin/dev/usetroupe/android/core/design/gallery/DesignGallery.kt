package dev.usetroupe.android.core.design.gallery

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.ShimmerText
import dev.usetroupe.android.core.design.StreamingCaret
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeShadow
import dev.usetroupe.android.core.design.TroupeSpacing
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TypingDots
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.keycap
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSearchField
import dev.usetroupe.android.core.design.troupeShadow

/** The gallery's pages; each fits one 412x915dp phone screen. */
enum class GalleryPage { Colors, TypeAndLayout, Surfaces, Icons, Sheet }

/** Every token group and primitive of the design system, one page at a time. */
@Composable
fun DesignGallery(page: GalleryPage, modifier: Modifier = Modifier) {
    Column(
        modifier
            .fillMaxSize()
            .background(TroupeTheme.colors.background)
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        when (page) {
            GalleryPage.Colors -> ColorsPage()
            GalleryPage.TypeAndLayout -> TypeAndLayoutPage()
            GalleryPage.Surfaces -> SurfacesPage()
            GalleryPage.Icons -> IconsPage()
            GalleryPage.Sheet -> SheetPage()
        }
    }
}

/** All pages in one scrolling column, for a debug screen. */
@Composable
fun DesignGallery(modifier: Modifier = Modifier) {
    Column(modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        GalleryPage.entries.forEach { DesignGallery(it, Modifier.height(915.dp)) }
    }
}

private val Label = TextStyle(fontSize = 10.sp, lineHeight = 12.sp)

@Composable
private fun Heading(text: String) {
    Text(text, style = TroupeTheme.typography.sheetTitle, color = TroupeTheme.colors.foreground)
}

@Composable
private fun Caption(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        style = Label,
        color = TroupeTheme.colors.mutedForeground,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = modifier,
    )
}

// ---- Colors ----

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ColorsPage() {
    val colors = TroupeTheme.colors
    val swatches = remember(colors) { colors.tokens() }
    Heading("Colours (${swatches.size}) · ${if (colors.isDark) "dark" else "light"}")
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalArrangement = Arrangement.spacedBy(3.dp),
        maxItemsInEachRow = 3,
    ) {
        swatches.forEach { (name, color) ->
            Row(
                Modifier.weight(1f).height(21.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Box(
                    Modifier
                        .size(18.dp)
                        .background(checkerBase(colors), TroupeRadii.SmShape)
                        .background(color, TroupeRadii.SmShape)
                        .troupeShadow(TroupeShadow.parse("0 0 0 0.5px #80808080"), TroupeRadii.SmShape),
                )
                Caption(name, Modifier.weight(1f))
            }
        }
    }
}

private fun checkerBase(colors: TroupeColors): Color = if (colors.isDark) Color(0xFF303030) else Color(0xFFD8D8D8)

// ---- Type, spacing, radii, hairlines ----

@Composable
private fun TypeAndLayoutPage() {
    val colors = TroupeTheme.colors
    val t = TroupeTheme.typography
    Heading("Typography (phone scale)")
    listOf(
        "row 15/24" to t.row,
        "caption 15/24" to t.caption,
        "body 15/24" to t.body,
        "sheetTitle 16/24 medium" to t.sheetTitle,
        "sheetRowTitle 15/20" to t.sheetRowTitle,
        "sheetRowSubtitle 15/18" to t.sheetRowSubtitle,
        "button 15/24 medium" to t.button,
        "field 16/24" to t.field,
        "dialogTitle 18/18 semibold" to t.dialogTitle,
        "numeric 0123456789 tnum" to t.numeric,
        "code Paper Mono 15/24" to t.code,
    ).forEach { (name, style) ->
        Row(verticalAlignment = Alignment.CenterVertically) {
            Caption(name, Modifier.width(118.dp))
            Text("Agile 1469 · a4 6 9", style = style, color = colors.foreground, maxLines = 1)
        }
    }
    Text("What should we do in webapp?", style = t.hero, color = colors.foreground)

    Heading("Spacing (4dp unit)")
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.Bottom) {
        listOf(1f, 2f, 3f, 3.5f, 4f, 6f, 8f).forEach { n ->
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Box(Modifier.size(TroupeSpacing.step(n)).background(colors.primary))
                Caption(n.toString().removeSuffix(".0"))
            }
        }
    }

    Heading("Radii")
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        listOf(
            "4" to TroupeRadii.SmShape,
            "6" to TroupeRadii.MdShape,
            "8" to TroupeRadii.LgShape,
            "12" to TroupeRadii.XlShape,
            "14" to RoundedCornerShape(TroupeRadii.Sheet),
            "16" to TroupeRadii.XxlShape,
            "full" to TroupeRadii.Full,
        ).forEach { (name, shape) ->
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Box(Modifier.size(44.dp).background(colors.muted, shape))
                Caption(name)
            }
        }
    }

    Heading("Hairlines")
    Column(Modifier.fillMaxWidth().background(colors.popover, TroupeRadii.XlShape).padding(vertical = 4.dp)) {
        HairlineSample("0.5dp border", colors.border, TroupeHairline.Thin)
        HairlineSample("0.5dp popover-edge, inset 14", colors.popoverEdge, TroupeHairline.Thin, 14.dp)
        HairlineSample("1dp border", colors.border, TroupeHairline.Regular)
        HairlineSample("1dp field-border", colors.fieldBorder, TroupeHairline.Regular)
    }
}

@Composable
private fun HairlineSample(name: String, color: Color, width: Dp, inset: Dp = 0.dp) {
    Box(Modifier.fillMaxWidth().height(28.dp).hairlineTop(color, width, inset).padding(start = 14.dp), contentAlignment = Alignment.CenterStart) {
        Caption(name)
    }
}

// ---- Shadows, buttons, motion ----

@Composable
private fun SurfacesPage() {
    val colors = TroupeTheme.colors
    val s = TroupeTheme.shadows
    Heading("Shadows")
    val shadowSamples = listOf(
        "sm" to s.sm, "lg" to s.lg, "pill" to s.pill, "panel" to s.panel,
        "menu" to s.menu, "composer" to s.composer, "control" to s.control, "keycap" to s.keycap,
        "rail" to s.rail, "sheet" to s.mobileSheet,
    )
    shadowSamples.chunked(5).forEach { row ->
        Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            row.forEach { (name, shadow) ->
                Box(
                    Modifier.weight(1f).height(44.dp).troupeShadow(shadow, TroupeRadii.LgShape, fill = colors.card),
                    contentAlignment = Alignment.Center,
                ) { Caption(name) }
            }
        }
    }

    Heading("Buttons")
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        TroupeButton("Primary", onClick = {}, leadingIcon = TroupeIcons.Plus)
        TroupeButton("Secondary", onClick = {}, variant = TroupeButtonVariant.Secondary)
        TroupeButton("Ghost", onClick = {}, variant = TroupeButtonVariant.Ghost)
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        TroupeButton("Delete", onClick = {}, variant = TroupeButtonVariant.Destructive)
        TroupeButton("Disabled", onClick = {}, enabled = false)
        TroupeButton("Small", onClick = {}, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Sm)
    }
    Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
        TroupeIconButton(TroupeIcons.Menu, "Menu", onClick = {})
        TroupeIconButton(TroupeIcons.ChatEdit, "New chat", onClick = {})
        TroupeIconButton(TroupeIcons.MoreHorizontal, "More", onClick = {})
        Spacer(Modifier.width(8.dp))
        TroupeButton(onClick = {}, variant = TroupeButtonVariant.Primary, size = TroupeButtonSize.Icon) {
            Icon(TroupeIcons.Stop, contentDescription = "Stop", modifier = Modifier.size(18.dp))
        }
    }

    Heading("Keycap selection")
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        listOf("Chats", "Terminals", "Editors").forEachIndexed { i, label ->
            Box(
                Modifier
                    .then(if (i == 0) Modifier.keycap(TroupeRadii.MdShape) else Modifier)
                    .height(36.dp)
                    .padding(horizontal = 12.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(label, style = TroupeTheme.typography.row, color = if (i == 0) colors.foreground else colors.mutedForeground)
            }
        }
    }

    Heading("Motion (still frames)")
    Row(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
        ShimmerText("Thinking…")
        TroupeSpinner()
        TypingDots()
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Streaming", style = TroupeTheme.typography.row, color = colors.foreground)
            StreamingCaret()
        }
    }
}

// ---- Icons ----

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun IconsPage() {
    val colors = TroupeTheme.colors
    Heading("Icons (${TroupeIcons.byName.size}, Hugeicons stroke 1.5)")
    FlowRow(maxItemsInEachRow = 10, verticalArrangement = Arrangement.spacedBy(2.dp)) {
        TroupeIcons.byName.values.forEach { glyph ->
            Box(Modifier.weight(1f).height(38.dp), contentAlignment = Alignment.Center) {
                Icon(glyph(), contentDescription = null, tint = colors.foreground, modifier = Modifier.size(20.dp))
            }
        }
    }
}

// ---- Sheet primitives inline ----

@Composable
private fun SheetPage() {
    val colors = TroupeTheme.colors
    Heading("Sheet primitives")
    Column(
        Modifier.fillMaxWidth().background(colors.popover, TroupeRadii.SheetShape).padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        SheetGroup(label = "Agent") {
            SheetRow(title = "Claude Code", subtitle = "Anthropic · signed in", icon = TroupeIcons.Bot, selected = true, onClick = {})
            SheetRow(title = "Codex", icon = TroupeIcons.Bot, value = "gpt-5", chevron = true, onClick = {})
            SheetRow(title = "A very long agent name that runs past the end of the row", icon = TroupeIcons.Bot, onClick = {})
        }
        SheetGroup(label = "Settings") {
            SheetRow(title = "Permission mode", value = "Ask before edits, then a long tail", chevron = true, onClick = {})
            SheetRow(title = "Disabled row", enabled = false, onClick = {})
        }
        SheetSearchField(value = "", onValueChange = {}, placeholder = "Search models...", label = "Search models")
    }
}
