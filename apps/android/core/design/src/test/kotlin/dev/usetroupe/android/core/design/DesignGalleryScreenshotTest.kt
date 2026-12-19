package dev.usetroupe.android.core.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.gallery.DesignGallery
import dev.usetroupe.android.core.design.gallery.GalleryPage
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSearchField
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

// 412x915 dp is the PWA's phone viewport; xxhdpi gives a 1236x2745 image.
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class DesignGalleryScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun capture(name: String, dark: Boolean, content: @Composable () -> Unit) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Box(Modifier.fillMaxSize()) { content() }
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")
    }

    private fun gallery(page: GalleryPage, dark: Boolean) =
        capture("gallery_${page.name.lowercase()}_${if (dark) "dark" else "light"}", dark) { DesignGallery(page) }

    @Test fun colorsDark() = gallery(GalleryPage.Colors, dark = true)

    @Test fun colorsLight() = gallery(GalleryPage.Colors, dark = false)

    @Test fun typeAndLayoutDark() = gallery(GalleryPage.TypeAndLayout, dark = true)

    @Test fun typeAndLayoutLight() = gallery(GalleryPage.TypeAndLayout, dark = false)

    @Test fun surfacesDark() = gallery(GalleryPage.Surfaces, dark = true)

    @Test fun surfacesLight() = gallery(GalleryPage.Surfaces, dark = false)

    @Test fun iconsDark() = gallery(GalleryPage.Icons, dark = true)

    @Test fun iconsLight() = gallery(GalleryPage.Icons, dark = false)

    @Test fun sheetPrimitivesDark() = gallery(GalleryPage.Sheet, dark = true)

    @Test fun sheetPrimitivesLight() = gallery(GalleryPage.Sheet, dark = false)

    /** The model picker sheet of `05b-launcher-agent-picker.png`, for a side-by-side check. */
    @Test
    fun modelSheetDark() = capture("sheet_model_picker_dark", dark = true) {
        Backdrop()
        TroupeMobileSheet(visible = true, onDismissRequest = {}, title = "Select model") {
            SheetGroup {
                SheetRow(
                    title = "Fake Longrun",
                    overline = "Provider",
                    leading = { LetterAvatar("F") },
                    value = "48 available",
                    chevron = true,
                    onClick = {},
                )
            }
            SheetSearchField(value = "", onValueChange = {}, placeholder = "Search models...", label = "Search models")
            Text(
                "This agent gives no model choice.",
                style = TroupeTheme.typography.body,
                color = TroupeTheme.colors.foreground,
                textAlign = TextAlign.Center,
                modifier = Modifier.fillMaxWidth().padding(vertical = 24.dp),
            )
        }
    }

    @Test
    fun modelSheetLight() = capture("sheet_model_picker_light", dark = false) {
        Backdrop()
        TroupeMobileSheet(visible = true, onDismissRequest = {}, title = "Select model") {
            SheetGroup {
                SheetRow(title = "Fake Longrun", overline = "Provider", leading = { LetterAvatar("F") }, value = "48 available", chevron = true, onClick = {})
            }
            SheetSearchField(value = "", onValueChange = {}, placeholder = "Search models...", label = "Search models")
        }
    }

    /** Rows like the sub-agent list of `13b-subagents-sheet.png`, in a grouped sheet with a pushed view. */
    @Test
    fun subagentRowsSheetDark() = capture("sheet_rows_dark", dark = true) {
        Backdrop()
        TroupeMobileSheet(
            visible = true,
            onDismissRequest = {},
            title = "Subagents",
            path = listOf("subagents"),
        ) {
            SheetGroup(label = "2 working") {
                SheetRow(title = "Review the store", subtitle = "Read chat.ts · 4 tools", icon = TroupeIcons.Bot, value = "10s", chevron = true, onClick = {})
                SheetRow(title = "Review the host", subtitle = "Read client.rs · 3 tools", icon = TroupeIcons.Bot, value = "10s", chevron = true, onClick = {})
            }
            SheetGroup(label = "Mode") {
                SheetRow(title = "Ask before edits", selected = true, onClick = {})
                SheetRow(title = "Edit automatically", onClick = {})
                SheetRow(title = "Plan only, a long label that has to fade out at the end", onClick = {})
            }
        }
    }

    @Test
    fun phoneModalDark() = capture("phone_modal_dark", dark = true) {
        Backdrop()
        TroupePhoneModal(
            visible = true,
            onDismissRequest = {},
            title = "Delete chat?",
            message = "This removes the chat and its history from this host.",
            confirmLabel = "Delete",
            onConfirm = {},
            destructive = true,
        )
    }
}

/** A stand-in screen behind the overlays: the launcher's hero line. */
@Composable
private fun Backdrop() {
    val colors = TroupeTheme.colors
    Box(Modifier.fillMaxSize().background(colors.background)) {
        Row(
            Modifier.fillMaxWidth().height(56.dp).padding(horizontal = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            TroupeIconButton(TroupeIcons.Menu, "Menu", onClick = {}, iconSize = 20.dp)
            Column(Modifier.weight(1f)) {
                Text("Troupe", style = TroupeTheme.typography.sheetTitle, color = colors.foreground)
                Text("webapp-16bf · main", style = TroupeTheme.typography.caption, color = colors.mutedForeground)
            }
            TroupeIconButton(TroupeIcons.ChatEdit, "New chat", onClick = {}, iconSize = 20.dp)
            TroupeIconButton(TroupeIcons.MoreHorizontal, "More", onClick = {}, iconSize = 20.dp)
        }
        Text(
            "What should we do in webapp-16bf?",
            style = TroupeTheme.typography.hero,
            color = colors.mutedForeground,
            textAlign = TextAlign.Center,
            modifier = Modifier.align(Alignment.Center).fillMaxWidth(),
        )
    }
}

@Composable
private fun LetterAvatar(letter: String) {
    val colors = TroupeTheme.colors
    Box(Modifier.size(18.dp).background(colors.mutedForeground.copy(alpha = 0.25f), TroupeRadii.SmShape), contentAlignment = Alignment.Center) {
        Text(letter, color = colors.foreground, fontSize = 10.sp, lineHeight = 12.sp)
    }
}
