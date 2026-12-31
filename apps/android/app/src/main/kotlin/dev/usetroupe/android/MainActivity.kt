package dev.usetroupe.android

import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import dev.usetroupe.android.core.design.PhoneClock
import dev.usetroupe.android.core.design.read
import dev.usetroupe.android.nav.AppRoot
import dev.usetroupe.android.notifications.NoticeTap
import dev.usetroupe.android.notifications.NoticeTaps
import dev.usetroupe.android.platform.AndroidPhone
import dev.usetroupe.android.ui.HostsViewModel
import kotlinx.coroutines.launch

/**
 * The only activity. It shows [AppRoot], polls the Connect sign-in when the user comes back, and
 * hands pairing links (App Link or `troupe://pair`) and tapped notifications to it.
 */
class MainActivity : ComponentActivity() {
    private val app get() = application as TroupeApplication
    private var hosts: HostsViewModel? = null
    private val noticeTaps: NoticeTaps by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val c = app.container
        // Before the first screen, so a cold start opens this chat's computer and not the last one.
        if (savedInstanceState == null && !intent.isFromRecents) NoticeTap.placeOf(intent)?.let(noticeTaps::tap)
        val phone = AndroidPhone(this)
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) { c.signInUrls.collect(phone::openSignIn) }
        }
        setContent {
            AppRoot(
                graph = c,
                services = app.phone,
                phone = phone,
                noticeTaps = noticeTaps,
                onHosts = { model ->
                    hosts = model
                    // A cold start from a pairing link; a recreated activity already handled it.
                    if (savedInstanceState == null) intent?.let(::handleLink)
                },
                onExit = { moveTaskToBack(true) },
            )
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        NoticeTap.placeOf(intent)?.let(noticeTaps::tap)
        handleLink(intent)
    }

    override fun onStart() {
        PhoneClock.read(this)
        super.onStart()
    }

    override fun onResume() {
        super.onResume()
        hosts?.onResume()
    }

    override fun onStop() {
        super.onStop()
        app.container.drafts?.flush()
    }

    private fun handleLink(intent: Intent) {
        if (intent.action != Intent.ACTION_VIEW) return
        val uri = intent.dataString ?: return
        hosts?.onDeepLink(uri)
    }

    /** Reopened from Recents, where Android repeats the intent the app was first started with. */
    private val Intent.isFromRecents: Boolean get() = flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0

    companion object {
        /** The app as it was, without a browser tab that lies over it. */
        internal fun inFront(context: Context): Intent = Intent(context, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
    }
}
