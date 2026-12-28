package dev.usetroupe.android.feature.hosts

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.unit.Density
import com.github.takahirom.roborazzi.captureRoboImage
import com.google.zxing.BinaryBitmap
import com.google.zxing.RGBLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Devices and Add a device against mockup `s-devices`. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class DevicesScreenTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<DevicesEvent>()

    private val firefox = DeviceAskUi("new", "Firefox on Linux", "now", code = "482913")
    private val phone = DeviceRowUi("phone", "Pixel 9", DeviceKind.Phone, DeviceMay.MakeChanges, "now", thisPhone = true)
    private val laptop = DeviceRowUi("laptop", "Chrome on Laptop", DeviceKind.Computer, DeviceMay.MakeChanges, "2h")
    private val tablet = DeviceRowUi("tablet", "Tablet", DeviceKind.Browser, DeviceMay.ViewOnly, "3 Dec")
    private val state = DevicesUiState("Studio", body = DevicesBody.Ready(listOf(firefox), listOf(phone, laptop, tablet)))

    private fun DevicesUiState.asking(ask: DeviceAskUi) = copy(body = (body as DevicesBody.Ready).copy(asks = listOf(ask)))

    private fun show(state: DevicesUiState = this.state, dark: Boolean = true, fontScale: Float = 1f) = draw(dark, fontScale) { DevicesScreen(state) { events += it } }

    private fun draw(dark: Boolean = true, fontScale: Float = 1f, content: @Composable () -> Unit) {
        composeRule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
                TroupeTheme(dark = dark, reducedMotion = true, content = content)
            }
        }
        composeRule.waitForIdle()
    }

    private fun shot(name: String) = composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")

    @Test
    fun aNewDeviceWaitsOverTheOthers() {
        show()
        listOf("Firefox on Linux", "Wants to connect. Check that it shows this code.", "482 913", "This phone", "Chrome on Laptop", "3 Dec")
            .forEach { composeRule.onNodeWithText(it).assertIsDisplayed() }
        composeRule.onNodeWithContentDescription("4 8 2 9 1 3").assertExists()
        shot("s-devices_dark")
    }

    @Test
    fun light() {
        show(dark = false)
        shot("s-devices_light")
    }

    @Test
    fun largeTextKeepsBothButtonsOnTheScreen() {
        val long = firefox.copy(name = "Firefox Developer Edition on Ubuntu 26.04 in the workshop behind the house")
        show(state.asking(long), fontScale = 2f)
        composeRule.onNodeWithText("Approve").assertIsDisplayed()
        composeRule.onNodeWithText("Reject").assertIsDisplayed()
        shot("s-devices_text200_dark")
    }

    @Test
    @Config(qualifiers = "w360dp-h780dp-xxhdpi")
    fun narrow() {
        show()
        shot("s-devices_360_dark")
    }

    @Test
    fun theCardAndTheRowsAreEvents() {
        show()
        composeRule.onNodeWithText("Approve").performClick()
        composeRule.onNodeWithText("Reject").performClick()
        composeRule.onNodeWithText("Chrome on Laptop").performClick()
        composeRule.onNodeWithContentDescription("Add a device").performClick()
        composeRule.onNodeWithContentDescription("Back").performClick()
        assertEquals(
            listOf(DevicesEvent.Approve("new"), DevicesEvent.Reject("new"), DevicesEvent.Open("laptop"), DevicesEvent.Add, DevicesEvent.Back),
            events,
        )
    }

    @Test
    fun withoutItsCodeTheDeviceIsNotApproved() {
        show(state.asking(firefox.copy(code = null, typed = "4829")))
        composeRule.onNodeWithText("Wants to connect. Type the code it shows.").assertIsDisplayed()
        composeRule.onNodeWithText("Approve").assertIsNotEnabled()
        composeRule.onNodeWithText("Reject").assertIsEnabled()
        shot("s-devices_type_dark")
    }

    @Test
    fun fastDigitsStayInOrder() {
        show(state.asking(firefox.copy(code = null)))
        listOf("48", "2 9", "13").forEach { composeRule.onNodeWithContentDescription("Code of Firefox on Linux").performTextInput(it) }
        assertEquals(DevicesEvent.TypeCode("new", "482913"), events.last())
    }

    /** Android ended the app: the page gets its digits back, a new model has none. */
    @Test
    fun theDigitsOnTheScreenAreTheOnesApproveSends() {
        val restoration = StateRestorationTester(composeRule)
        var model by mutableStateOf(state.asking(firefox.copy(code = null)))
        restoration.setContent { TroupeTheme(dark = true, reducedMotion = true) { DevicesScreen(model) { model = model.after(it) } } }
        composeRule.onNodeWithContentDescription("Code of Firefox on Linux").performTextInput("482913")
        composeRule.onNodeWithText("Approve").assertIsEnabled()

        model = state.asking(firefox.copy(code = null))
        restoration.emulateSavedInstanceStateRestore()
        composeRule.onNodeWithText("Approve").assertIsEnabled()

        // The computer did not answer: the model starts over, the field keeps its text.
        model = state.asking(firefox.copy(code = null, typed = "482913", busy = true))
        composeRule.waitForIdle()
        model = state.asking(firefox.copy(code = null))
        composeRule.onNodeWithText("Approve").assertIsEnabled()
    }

    private fun DevicesUiState.after(event: DevicesEvent): DevicesUiState {
        val ask = (body as DevicesBody.Ready).asks.single()
        return if (event is DevicesEvent.TypeCode) asking(ask.copy(typed = event.code)) else this
    }

    @Test
    fun aWrongCodeSaysSo() {
        show(state.asking(firefox.copy(code = null, wrongCode = true)))
        composeRule.onNodeWithText("That code does not match. Type the code it shows now.").assertIsDisplayed()
        shot("s-devices_wrong_dark")
    }

    @Test
    fun aDeviceThatAsksToMakeChangesHasItsOwnAnswers() {
        show(state.asking(firefox.copy(name = "Tablet", wantsChanges = true)))
        composeRule.onNodeWithText("Wants to make changes. Check that it shows this code.").assertIsDisplayed()
        composeRule.onNodeWithText("Keep view only").performClick()
        assertEquals(listOf<DevicesEvent>(DevicesEvent.Reject("new")), events)
        shot("s-devices_changes_dark")
    }

    @Test
    fun theQuestionRepeatsTheNameTheCodeAndWhatItMayDo() {
        show(state.copy(confirm = DeviceConfirm.LetIn(firefox, "482913")))
        composeRule.onNodeWithText("Approve Firefox on Linux?").assertIsDisplayed()
        composeRule.onNodeWithText("It can read chats and files, and change nothing.").assertIsDisplayed()
        shot("s-devices_confirm_dark")
    }

    @Test
    fun aDevicesSheet() {
        show(state.copy(opened = laptop))
        composeRule.onNodeWithText("It can read chats and files, and change nothing.").performClick()
        composeRule.onNodeWithText("Remove this device").performClick()
        assertEquals(listOf(DevicesEvent.SetMay(DeviceMay.ViewOnly), DevicesEvent.Remove), events)
        shot("s-devices_sheet_dark")
    }

    @Test
    fun aComputerThatIsTooOldTurnsTheAccessRowsOffAndKeepsRemove() {
        show(state.copy(opened = laptop, accessLocked = DevicesCopy.updateToChange("Studio")))
        composeRule.onNodeWithText("Update Troupe on Studio to change this from here.").assertIsDisplayed()
        composeRule.onNodeWithText("It can read chats and files, and change nothing.").assertIsNotEnabled().performClick()
        composeRule.onNodeWithText("Remove this device").performClick()
        assertEquals(listOf<DevicesEvent>(DevicesEvent.Remove), events)
        shot("s-devices_too_old_dark")
    }

    @Test
    fun whoCameInIsNamedOverTheList() {
        show(state.copy(cameIn = "Firefox on Linux", body = DevicesBody.Ready(emptyList(), listOf(phone, laptop))))
        composeRule.onNodeWithText("Firefox on Linux can now open this computer. It can only look.").assertIsDisplayed()
        shot("s-devices_came_in_dark")
    }

    @Test
    fun loweringThisPhoneSaysWhatHappens() {
        show(state.copy(opened = phone, confirm = DeviceConfirm.LowerThisPhone(phone)))
        composeRule.onNodeWithText("Change this phone to View only?").assertIsDisplayed()
        shot("s-devices_lower_self_dark")
    }

    @Test
    fun removingThisPhoneSaysWhatHappens() {
        show(state.copy(confirm = DeviceConfirm.Remove(phone)), dark = false)
        composeRule.onNodeWithText("Remove this phone?").assertIsDisplayed()
        composeRule.onNodeWithText("Remove").performClick()
        assertEquals(listOf<DevicesEvent>(DevicesEvent.Confirm), events)
        shot("s-devices_remove_self_light")
    }

    @Test
    fun aPhoneThatMayOnlyLookSeesNoControls() {
        show(DevicesUiState("Studio", body = DevicesBody.Note(DevicesCopy.NOT_ALLOWED)))
        composeRule.onNodeWithContentDescription("Add a device").assertDoesNotExist()
        composeRule.onNodeWithText("Approve").assertDoesNotExist()
        shot("s-devices_view_only_dark")
    }

    private val ready = AddDeviceUiState("Studio", stage = AddDeviceStage.Ready(LINK, 95))

    @Test
    fun addADevice() {
        val sent = mutableListOf<AddDeviceEvent>()
        draw { AddDeviceScreen(ready) { sent += it } }
        composeRule.onNodeWithText("Works once, for 1:35 more").assertIsDisplayed()
        composeRule.onNodeWithText("Copy link").performClick()
        composeRule.onNodeWithText("Share link").performClick()
        assertEquals(listOf(AddDeviceEvent.Copy, AddDeviceEvent.Share), sent)
        shot("s-add-device_dark")
    }

    @Test
    fun addADeviceLight() {
        draw(dark = false) { AddDeviceScreen(ready) {} }
        shot("s-add-device_light")
    }

    @Test
    fun addADeviceLargeText() {
        draw(fontScale = 2f) { AddDeviceScreen(ready) {} }
        composeRule.onNodeWithText("Copy link").performScrollTo().assertIsDisplayed()
        shot("s-add-device_text200_dark")
    }

    @Test
    fun anExpiredCodeOffersANewOne() {
        val sent = mutableListOf<AddDeviceEvent>()
        draw { AddDeviceScreen(ready.copy(stage = AddDeviceStage.Expired)) { sent += it } }
        composeRule.onNodeWithText("New code").performClick()
        assertEquals(listOf<AddDeviceEvent>(AddDeviceEvent.NewCode), sent)
        shot("s-add-device_expired_dark")
    }

    @Test
    fun withoutTheComputerThePageSaysSoInWords() {
        val words = "Not connected. A new device can connect when this computer is back."
        var shown by mutableStateOf(ready.copy(connected = false))
        draw { AddDeviceScreen(shown) {} }
        composeRule.onNodeWithText(words).assertIsDisplayed()
        shot("s-add-device_offline_dark")
        shown = ready.copy(connected = false, stage = AddDeviceStage.Failed(words))
        composeRule.onNodeWithText(words).assertIsDisplayed()
        shown = ready
        composeRule.onNodeWithText(words).assertDoesNotExist()
    }

    /** What the camera of the other device reads. */
    @Test
    fun theQrCodeHoldsTheWholeLink() {
        val matrix = qrMatrix(LINK)
        val quiet = 4
        val scale = 4
        val side = (matrix.width + 2 * quiet) * scale
        val pixels = IntArray(side * side) { i ->
            val x = (i % side) / scale - quiet
            val y = (i / side) / scale - quiet
            val dark = x in 0 until matrix.width && y in 0 until matrix.height && matrix.get(x, y) == 1.toByte()
            if (dark) 0xFF000000.toInt() else 0xFFFFFFFF.toInt()
        }
        val read = QRCodeReader().decode(BinaryBitmap(HybridBinarizer(RGBLuminanceSource(side, side, pixels))))
        assertEquals(LINK, read.text)
    }

    private companion object {
        /** As long as a link over Troupe Connect gets. */
        val LINK = "https://app.example.dev/#pair=${"c".repeat(43)}&host=0f8c1f8e-3c1e-4a52-9a7e-2f1f8f6d9c11&key=${"k".repeat(43)}" +
            "&spki=${"S".repeat(122)}&relay=https%3A%2F%2Fconnect.example.dev"
    }

    @Test
    @Config(qualifiers = "w320dp-h640dp-xhdpi")
    fun onTheSmallestPhone() = everyPage("320", textScale = 1f)

    @Test
    @Config(qualifiers = "w360dp-h800dp-xhdpi")
    fun atOneAndAHalfTheTextSize() = everyPage("150", textScale = 1.5f)

    private val pages: Map<String, @Composable () -> Unit> = mapOf(
        "devices" to @Composable { DevicesScreen(state) {} },
        "devices-type" to @Composable { DevicesScreen(state.asking(firefox.copy(code = null, wrongCode = true))) {} },
        "add-device" to @Composable { AddDeviceScreen(ready) {} },
    )

    /** The top of each page, and its end. */
    private fun everyPage(size: String, textScale: Float) {
        var name by mutableStateOf(pages.keys.first())
        composeRule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, textScale)) {
                TroupeTheme(dark = true, reducedMotion = true) { key(name) { pages.getValue(name)() } }
            }
        }
        pages.keys.forEach { page ->
            name = page
            composeRule.waitForIdle()
            composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/small/$size-$page.png")
            repeat(4) { composeRule.onRoot().performTouchInput { swipeUp() } }
            composeRule.waitForIdle()
            composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/small/$size-$page-end.png")
        }
    }
}
