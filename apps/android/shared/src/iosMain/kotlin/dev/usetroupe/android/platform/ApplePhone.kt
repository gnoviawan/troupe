package dev.usetroupe.android.platform

import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaItem
import dev.usetroupe.android.ui.ReplyMediaLoader
import dev.usetroupe.android.ui.SIGNED_IN
import dev.usetroupe.android.ui.saveMedia
import dev.usetroupe.android.ui.shareMedia
import platform.AVFoundation.AVAuthorizationStatusAuthorized
import platform.AVFoundation.AVCaptureDevice
import platform.AVFoundation.AVMediaTypeVideo
import platform.AVFoundation.authorizationStatusForMediaType
import platform.AuthenticationServices.ASPresentationAnchor
import platform.AuthenticationServices.ASWebAuthenticationPresentationContextProvidingProtocol
import platform.AuthenticationServices.ASWebAuthenticationSession
import platform.Foundation.NSDate
import platform.Foundation.NSURL
import platform.Foundation.dateWithTimeIntervalSinceNow
import platform.UIKit.UIActivityViewController
import platform.UIKit.UIApplication
import platform.UIKit.UIApplicationOpenNotificationSettingsURLString
import platform.UIKit.UIApplicationOpenSettingsURLString
import platform.UIKit.UIPasteboard
import platform.UIKit.UIPasteboardOptionExpirationDate
import platform.UIKit.UIPasteboardOptionLocalOnly
import platform.UIKit.UIUserInterfaceStyle
import platform.UIKit.UIViewController
import platform.UIKit.UIWindow
import platform.darwin.NSObject

/** [Phone] around the controller that fills the window. [show] says a line, [theme] takes the bars of [Phone.followTheme]. */
internal class ApplePhone(
    private val controller: UIViewController,
    private val show: (String) -> Unit,
    private val theme: (darkStatusBar: Boolean, darkNavigationBar: Boolean) -> Unit,
) : Phone {
    private var style = UIUserInterfaceStyle.UIUserInterfaceStyleUnspecified
    private var signIn: ASWebAuthenticationSession? = null

    override fun copy(text: String, secret: Boolean) {
        val board = UIPasteboard.generalPasteboard
        if (!secret) {
            board.string = text
            return
        }
        // Not to the person's other devices, and gone after ten minutes.
        val limits = mapOf<Any?, Any?>(UIPasteboardOptionLocalOnly to true, UIPasteboardOptionExpirationDate to NSDate.dateWithTimeIntervalSinceNow(600.0))
        board.setItems(listOf(mapOf<Any?, Any?>("public.utf8-plain-text" to text)), options = limits)
    }

    override fun pastedText(): String? = UIPasteboard.generalPasteboard.string?.takeIf { it.isNotBlank() }

    override fun share(text: String) {
        present(UIActivityViewController(listOf(text), applicationActivities = null))
    }

    /** A page of the system stands over the app's and has the phone's theme, its keyboard too, unless it is told. */
    private fun present(page: UIViewController) {
        page.overrideUserInterfaceStyle = style
        controller.presentViewController(page, animated = true, completion = null)
    }

    override suspend fun share(item: ReplyMediaItem, loader: ReplyMediaLoader): Boolean = shareMedia(item, loader, ::present)

    override suspend fun save(item: ReplyMediaItem, loader: ReplyMediaLoader): SaveResult = saveMedia(item, loader)

    override fun say(line: String) = show(line)

    override val cameraAllowed: Boolean
        get() = AVCaptureDevice.authorizationStatusForMediaType(AVMediaTypeVideo) == AVAuthorizationStatusAuthorized

    override fun openAppSettings() = openUrl(UIApplicationOpenSettingsURLString)

    override fun openNotificationSettings() = openUrl(UIApplicationOpenNotificationSettingsURLString)

    override fun openUrl(url: String) {
        val address = NSURL.URLWithString(url) ?: return
        UIApplication.sharedApplication.openURL(address, options = emptyMap<Any?, Any>(), completionHandler = null)
    }

    /**
     * Safari's own page over the app, so the person is signed in there already. Troupe Connect does not come back
     * to the app from its page: [closeSignIn] takes it away once the app has heard that the sign-in is done.
     */
    override fun openSignIn(url: String) {
        val address = NSURL.URLWithString(url) ?: return
        closeSignIn()
        signIn = ASWebAuthenticationSession(address, callbackURLScheme = SIGNED_IN.substringBefore(':')) { _, _ -> signIn = null }.apply {
            presentationContextProvider = anchor
            start()
        }
    }

    override fun closeSignIn() {
        signIn?.cancel()
        signIn = null
    }

    override fun followTheme(dark: Boolean, darkStatusBar: Boolean, darkNavigationBar: Boolean) {
        style = if (dark) UIUserInterfaceStyle.UIUserInterfaceStyleDark else UIUserInterfaceStyle.UIUserInterfaceStyleLight
        theme(darkStatusBar, darkNavigationBar)
    }

    private val anchor = object : NSObject(), ASWebAuthenticationPresentationContextProvidingProtocol {
        override fun presentationAnchorForWebAuthenticationSession(session: ASWebAuthenticationSession): ASPresentationAnchor =
            controller.view.window ?: UIWindow()
    }
}
