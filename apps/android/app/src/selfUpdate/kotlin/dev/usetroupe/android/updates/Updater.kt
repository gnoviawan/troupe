package dev.usetroupe.android.updates

import dev.usetroupe.android.updates.Update.Why
import java.io.IOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.dropWhile
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/**
 * Decides when the nightly looks for a new version, downloads it and installs it. By itself it uses only
 * Wi-Fi, and installs only while nobody uses the app and nothing of theirs is on its way. Each version is
 * given to Android once; after that only the person tries it again.
 */
internal class Updater(
    private val feed: UpdateFeed,
    private val phone: UpdatePhone,
    private val memory: UpdateMemory,
    private val files: UpdateFiles,
    private val scope: CoroutineScope,
    private val clock: () -> Long = System::currentTimeMillis,
) : AppUpdates {
    private val update = MutableStateFlow<Update?>(null)
    private val turn = Mutex()

    override val state: StateFlow<UpdatesState?> = combine(memory.kept, update) { kept, update ->
        update?.let { UpdatesState(kept.automatic, it, kept.putAway) }
    }.stateIn(scope, SharingStarted.Eagerly, null)

    override fun start() {
        scope.launch {
            phone.plan(memory.read().automatic)
            step { resting() }
            // Until it was on the screen, a job started the app, and that job does the looking.
            // The person can leave while it downloads.
            phone.inFront.dropWhile { !it }.collect { inFront -> if (inFront) launch { byItself() } else left() }
        }
    }

    override fun setAutomatic(on: Boolean) {
        scope.launch {
            memory.change { it.copy(automatic = on) }
            phone.plan(on)
            byItself()
        }
    }

    override fun putAway(version: NewVersion) {
        scope.launch { memory.change { it.copy(putAway = version.code) } }
    }

    override fun proceed() {
        val tapped = update.value
        scope.launch {
            step {
                val now = update.value ?: resting()
                // A second tap finds that the first one has changed something.
                if (now == tapped && now !is Update.Installing) goOn() else now
            }
        }
    }

    /** The app came to the front, or the phone has a moment for it. */
    suspend fun byItself() = step {
        val kept = memory.read()
        if (!kept.automatic) return@step resting()
        if (phone.now().unmetered && kept.askedAt.isOver(HOUR_MS)) look()
        val fetches = resting() is Update.Found && phone.now().unmetered && kept.fetchedAt.isOver(HOUR_MS)
        if (fetches) newer()?.let { fetch(it) }
        val rest = resting()
        val installs = rest is Update.Ready && !rest.byHand && phone.now().isFree
        if (installs) newer()?.let { install(it) { phone.now().isFree } } ?: rest else rest
    }

    /** Android ended an installation without replacing this app: [why], or null when the person said no. */
    fun ended(why: Why?) {
        scope.launch {
            step {
                val release = newer()
                if (release != null && why != null) failed(release, why) else resting()
            }
        }
    }

    /** The person left the app: the time to install what is there, or to get what is not. */
    private suspend fun left() {
        // Android drops the jobs of an app that was stopped by force, also some seconds after it was opened again.
        phone.plan(memory.read().automatic)
        val waits = when (val now = update.value) {
            is Update.Found -> !now.byHand
            is Update.Ready -> !now.byHand
            is Update.Downloading -> true
            // Somebody who looked in while it was being copied has stopped it.
            is Update.Installing -> true
            else -> false
        }
        if (waits) phone.comeBack()
    }

    private suspend fun goOn(): Update {
        val known = newer()
        if (known != null && files.ready(known) != null) return install(known) { true }
        update.value = known?.let { Update.Downloading(it.version) } ?: Update.Looking
        look()?.let { return Update.Failed(known?.version, it) }
        val release = newer() ?: return resting()
        // The person has not seen yet how large this one is.
        val isNews = release.versionCode != known?.versionCode
        if (isNews && !(phone.now().unmetered && memory.read().automatic)) return resting()
        return fetch(release)?.let { Update.Failed(release.version, it) } ?: resting()
    }

    /** One thing at a time. What [work] gives is how it stands after it. */
    private suspend fun step(work: suspend () -> Update) = turn.withLock {
        val next = try {
            work()
        } catch (e: CancellationException) {
            withContext(NonCancellable) {
                phone.drop()
                update.value = resting()
            }
            throw e
        }
        update.value = next
    }

    /** How it stands while nothing is being done. */
    private suspend fun resting(): Update {
        val kept = memory.read()
        val release = newer()
        files.keepOnly(release)
        val code = release?.versionCode
        val failed = kept.failed?.takeIf { it.code == code }
        return when {
            !phone.now().mayInstall -> Update.NeedsPermission(release?.version)
            release == null -> if (kept.answeredAt.isOver(2 * DAY_MS)) Update.NotLooked else Update.UpToDate
            failed != null -> Update.Failed(release.version, failed.why)
            files.ready(release) != null -> Update.Ready(release.version, byHand = !kept.automatic || phone.asksEachTime || kept.tried == code)
            else -> Update.Found(release.version, byHand = !kept.automatic)
        }
    }

    private suspend fun newer(): Release? = memory.read().release?.takeIf { it.versionCode > phone.installed }

    private suspend fun look(): Why? {
        memory.change { it.copy(askedAt = clock()) }
        val release = try {
            feed.latest()
        } catch (_: UpdateFeed.NotThere) {
            return Why.HalfPublished
        } catch (_: IOException) {
            return Why.Unreachable
        }
        memory.change { it.copy(answeredAt = clock(), release = release) }
        return null
    }

    private suspend fun fetch(release: Release): Why? {
        update.value = Update.Downloading(release.version)
        val why = files.take(release, feed) { phone.accepts(it, release) }
        // Not before: one that was cut off may begin again at once.
        memory.change { it.copy(fetchedAt = clock()) }
        if (why != null) failed(release, why) else memory.change { it.copy(failed = null) }
        return why
    }

    /** [stillGoes] is asked again at the last moment: the person can be back by then. */
    private suspend fun install(release: Release, stillGoes: () -> Boolean): Update {
        val file = files.ready(release) ?: return resting()
        update.value = Update.Installing(release.version)
        phone.stage(file, release)?.let { return failed(release, it) }
        // As one piece: a job that is stopped in between would leave an attempt behind that never was.
        return withContext(NonCancellable) {
            val before = memory.read().tried
            // Before Android has it: from then on this app can end at any moment.
            memory.change { it.copy(tried = release.versionCode) }
            if (stillGoes()) {
                phone.install()?.let { failed(release, it) } ?: Update.Installing(release.version)
            } else {
                phone.drop()
                memory.change { it.copy(tried = before) }
                resting()
            }
        }
    }

    private suspend fun failed(release: Release, why: Why): Update {
        // The others pass by themselves.
        if (why == Why.WrongFile || why == Why.Refused) memory.change { it.copy(failed = Kept.Failure(release.versionCode, why)) }
        return Update.Failed(release.version, why)
    }

    private val Moment.isFree: Boolean
        get() = awayMs != null && awayMs >= AWAY_MS && !unfinished && (!noticesUp || installedForMs >= DAY_MS)

    /** This moment is longer ago than [ms], or the clock of the phone was put back. */
    private fun Long.isOver(ms: Long): Boolean = clock() - this !in 0 until ms

    companion object {
        /** So long the person has left the app before it is replaced. */
        const val AWAY_MS = 5 * 60_000L
        private const val HOUR_MS = 60 * 60_000L
        private const val DAY_MS = 24 * HOUR_MS
    }
}
