package dev.usetroupe.android.updates

import android.annotation.SuppressLint
import android.app.Application
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobScheduler
import android.content.ComponentName
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Build
import android.os.SystemClock
import androidx.core.content.getSystemService
import androidx.core.content.pm.PackageInfoCompat
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import dev.usetroupe.android.updates.Update.Why
import java.io.File
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.withContext

/** [UpdatePhone] over Android's package installer and job scheduler. To be made on the main thread. */
internal class AndroidPhone(private val app: Application, private val unfinished: () -> Boolean) : UpdatePhone {
    private val packages = app.packageManager
    private val installer = packages.packageInstaller

    /** The session with the copy that waits for [install] or [drop]. */
    private var staged: Int? = null
    private val own: PackageInfo = packages.getPackageInfo(app.packageName, 0)
    private val lifecycle = ProcessLifecycleOwner.get().lifecycle

    /** Null until the app was on the screen: a job that starts the app finds nobody there. */
    private var leftAt: Long? = null

    init {
        lifecycle.addObserver(
            object : DefaultLifecycleObserver {
                override fun onStop(owner: LifecycleOwner) {
                    leftAt = SystemClock.elapsedRealtime()
                }
            },
        )
    }

    override val installed: Long = PackageInfoCompat.getLongVersionCode(own)

    override val asksEachTime: Boolean get() = Build.VERSION.SDK_INT < Build.VERSION_CODES.S

    override val inFront: Flow<Boolean> = lifecycle.currentStateFlow.map { it.isAtLeast(Lifecycle.State.STARTED) }.distinctUntilChanged()

    override fun now() = Moment(
        unmetered = app.getSystemService<ConnectivityManager>()?.run { getNetworkCapabilities(activeNetwork) }
            ?.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) == true,
        mayInstall = packages.canRequestPackageInstalls(),
        awayMs = when {
            lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED) -> null
            else -> leftAt?.let { SystemClock.elapsedRealtime() - it } ?: Long.MAX_VALUE
        },
        unfinished = unfinished(),
        noticesUp = app.getSystemService<NotificationManager>()?.activeNotifications?.isNotEmpty() == true,
        installedForMs = System.currentTimeMillis() - own.lastUpdateTime,
    )

    // The one way to read who signed a file that is not installed on every Android from 8 on. Android checks the
    // signature itself; this only keeps a wrong file from being offered.
    @Suppress("DEPRECATION")
    @SuppressLint("PackageManagerGetSignatures")
    override suspend fun accepts(apk: File, release: Release): Boolean = withContext(Dispatchers.IO) {
        val new = packages.getPackageArchiveInfo(apk.path, PackageManager.GET_SIGNATURES) ?: return@withContext false
        val signed = packages.getPackageInfo(app.packageName, PackageManager.GET_SIGNATURES).signatures?.toSet()
        new.packageName == app.packageName &&
            PackageInfoCompat.getLongVersionCode(new).let { it == release.versionCode && it > installed } &&
            !signed.isNullOrEmpty() && new.signatures?.toSet() == signed
    }

    override suspend fun stage(apk: File, release: Release): Why? = withContext(Dispatchers.IO) {
        try {
            // What an earlier run left there.
            installer.mySessions.forEach { drop(it.sessionId) }
            val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
                setAppPackageName(app.packageName)
                setSize(release.size)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
            }
            val id = installer.createSession(params)
            staged = id
            val copied = installer.openSession(id).use { session ->
                session.openWrite("base.apk", 0, release.size).use { out ->
                    apk.inputStream().use { it.sha256 { bytes, count -> out.write(bytes, 0, count) } }.also { session.fsync(out) }
                }
            }
            if (copied == release.sha256) return@withContext null
            drop()
            Why.WrongFile
        } catch (_: IOException) {
            drop()
            Why.Room
        } catch (_: SecurityException) {
            drop()
            Why.Refused
        }
    }

    override fun install(): Why? {
        val id = staged ?: return Why.Refused
        return try {
            installer.openSession(id).use { it.commit(result(id).intentSender) }
            staged = null
            null
        } catch (_: IOException) {
            drop()
            Why.Room
        } catch (_: SecurityException) {
            drop()
            Why.Refused
        }
    }

    override fun drop() {
        staged?.let(::drop)
        staged = null
    }

    private fun drop(session: Int) {
        // What becomes of it is no news any more.
        result(session).cancel()
        try {
            installer.abandonSession(session)
        } catch (_: SecurityException) {
            // Android has dropped it already.
        }
    }

    /** Where Android says what became of the session [id]. */
    private fun result(id: Int): PendingIntent {
        // Android writes the answer into it, and only Android gets it.
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
        return PendingIntent.getBroadcast(app, id, Intent(app, UpdateReceiver::class.java).setAction(UpdateReceiver.ENDED), flags)
    }

    override fun plan(on: Boolean) {
        val jobs = app.getSystemService<JobScheduler>() ?: return
        if (!on) {
            jobs.cancel(LOOK_JOB)
            jobs.cancel(COME_BACK_JOB)
        } else if (jobs.getPendingJob(LOOK_JOB) == null) {
            jobs.schedule(
                job(LOOK_JOB)
                    .setPeriodic(TimeUnit.HOURS.toMillis(6))
                    .setRequiredNetworkType(JobInfo.NETWORK_TYPE_UNMETERED)
                    .setPersisted(true)
                    .build(),
            )
        }
    }

    override fun comeBack() {
        app.getSystemService<JobScheduler>()?.schedule(job(COME_BACK_JOB).setMinimumLatency(Updater.AWAY_MS + 30_000).build())
    }

    private fun job(id: Int) = JobInfo.Builder(id, ComponentName(app, UpdateJobService::class.java))

    private companion object {
        const val LOOK_JOB = 7301
        const val COME_BACK_JOB = 7302
    }
}
