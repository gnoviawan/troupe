package dev.usetroupe.android.platform

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.PersistableBundle
import android.provider.Settings
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.browser.customtabs.CustomTabsIntent
import androidx.core.content.ContextCompat
import androidx.core.net.toUri
import dev.usetroupe.android.MainActivity
import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaItem
import dev.usetroupe.android.ui.ReplyMediaLoader
import dev.usetroupe.android.ui.saveMedia
import dev.usetroupe.android.ui.shareMedia

/** [Phone] around [activity]. */
internal class AndroidPhone(private val activity: ComponentActivity) : Phone {
    override fun copy(text: String, secret: Boolean) = activity.copyText(text, secret)

    override fun pastedText(): String? = activity.getSystemService(ClipboardManager::class.java)?.primaryClip
        ?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(activity)?.toString()?.takeIf { it.isNotBlank() }

    override fun share(text: String) {
        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
        activity.startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    override suspend fun share(item: ReplyMediaItem, loader: ReplyMediaLoader) = shareMedia(activity, item, loader)

    override suspend fun save(item: ReplyMediaItem, loader: ReplyMediaLoader) = saveMedia(activity, item, loader)

    override fun say(line: String) = Toast.makeText(activity, line, Toast.LENGTH_SHORT).show()

    override val cameraAllowed: Boolean
        get() = ContextCompat.checkSelfPermission(activity, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED

    override fun openAppSettings() {
        val page = Uri.fromParts("package", activity.packageName, null)
        activity.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, page).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    override fun openNotificationSettings() {
        activity.startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, activity.packageName))
    }

    override fun openUrl(url: String) {
        try {
            activity.startActivity(Intent(Intent.ACTION_VIEW, url.toUri()))
        } catch (_: ActivityNotFoundException) {
            // No browser: nothing to open it with.
        }
    }

    override fun openSignIn(url: String) {
        try {
            CustomTabsIntent.Builder().setShowTitle(true).build().launchUrl(activity, url.toUri())
        } catch (_: ActivityNotFoundException) {
            openUrl(url)
        }
    }

    /** Android refuses this when the browser is in a task of its own; then its page comes back. */
    override fun closeSignIn() = activity.startActivity(MainActivity.inFront(activity))

    /** The background is the theme's, or a scrim. */
    override fun followTheme(dark: Boolean, darkStatusBar: Boolean, darkNavigationBar: Boolean) {
        fun bar(dark: Boolean) = if (dark) SystemBarStyle.dark(Color.TRANSPARENT) else SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT)
        activity.enableEdgeToEdge(statusBarStyle = bar(darkStatusBar), navigationBarStyle = bar(darkNavigationBar))
    }
}

internal fun Context.copyText(text: String, secret: Boolean) {
    val clip = ClipData.newPlainText("Troupe", text)
    if (secret && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        clip.description.extras = PersistableBundle().apply { putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true) }
    }
    getSystemService(ClipboardManager::class.java)?.setPrimaryClip(clip)
}
