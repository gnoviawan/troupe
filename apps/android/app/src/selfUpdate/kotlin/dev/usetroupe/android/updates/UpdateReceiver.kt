package dev.usetroupe.android.updates

import android.content.ActivityNotFoundException
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import androidx.core.content.IntentCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import dev.usetroupe.android.TroupeApplication
import dev.usetroupe.android.updates.Update.Why

/**
 * What Android made of an installation. It also hears that this app was replaced and does nothing then: that
 * starts the app, and the start ([Updater.start]) plans the next look and deletes the file.
 */
class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != ENDED) return
        val updater = (context.applicationContext as TroupeApplication).updates as Updater
        when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_SUCCESS -> Unit
            PackageInstaller.STATUS_PENDING_USER_ACTION -> if (!asks(context, intent)) {
                context.packageManager.packageInstaller.abandonSession(intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, 0))
                updater.ended(null)
            }
            PackageInstaller.STATUS_FAILURE_ABORTED -> updater.ended(null)
            PackageInstaller.STATUS_FAILURE_STORAGE -> updater.ended(Why.Room)
            else -> updater.ended(Why.Refused)
        }
    }

    /** Shows Android's question, unless the person is not here to answer it. */
    private fun asks(context: Context, intent: Intent): Boolean {
        if (!ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) return false
        val question = IntentCompat.getParcelableExtra(intent, Intent.EXTRA_INTENT, Intent::class.java) ?: return false
        return try {
            context.startActivity(question.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            true
        } catch (_: ActivityNotFoundException) {
            false
        }
    }

    internal companion object {
        const val ENDED = "dev.usetroupe.android.updates.ENDED"
    }
}
