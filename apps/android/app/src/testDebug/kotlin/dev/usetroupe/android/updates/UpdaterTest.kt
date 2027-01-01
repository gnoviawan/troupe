package dev.usetroupe.android.updates

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.emptyPreferences
import dev.usetroupe.android.ui.MainDispatcherRule
import dev.usetroupe.android.updates.Update.Why
import java.io.File
import java.io.IOException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.yield
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** A phone with version 1000 on it, and GitHub with a newer one. What the person sees, and what Android is given. */
@OptIn(ExperimentalCoroutinesApi::class)
class UpdaterTest {
    @get:Rule
    val main = MainDispatcherRule()

    @get:Rule
    val temp = TemporaryFolder()

    private class Github(code: Long) : UpdateFeed {
        var file = "the app, version $code".toByteArray()
        var release = Release(code, file.size.toLong(), file.inputStream().sha256())
        var silent: IOException? = null
        var slow = false
        var whileLooking: () -> Unit = {}
        var looks = 0
        var downloads = 0

        fun publish(code: Long) {
            file = "the app, version $code".toByteArray()
            release = Release(code, file.size.toLong(), file.inputStream().sha256())
        }

        override suspend fun latest(): Release {
            looks++
            whileLooking()
            silent?.let { throw it }
            return release
        }

        override suspend fun download(to: File, atMost: Long) {
            downloads++
            to.writeBytes(file)
            if (slow) awaitCancellation()
        }
    }

    private class Phone : UpdatePhone {
        override var installed = 1000L
        override var asksEachTime = false
        override val inFront = MutableStateFlow(false)
        var moment = Moment(unmetered = true, mayInstall = true, awayMs = Long.MAX_VALUE, unfinished = false, noticesUp = false, installedForMs = HOUR)
        var ours = true
        var planned = false
        var comebacks = 0
        var staged: Long? = null
        var whileStaging: suspend () -> Unit = {}

        /** The versions Android was given. */
        val given = mutableListOf<Long>()

        override fun now() = moment

        override suspend fun accepts(apk: File, release: Release) = ours

        override suspend fun stage(apk: File, release: Release): Why? {
            staged = release.versionCode
            whileStaging()
            return null
        }

        override fun install(): Why? {
            given += staged!!
            staged = null
            return null
        }

        override fun drop() {
            staged = null
        }

        override fun plan(on: Boolean) {
            planned = on
        }

        override fun comeBack() {
            comebacks++
        }
    }

    private class Store : DataStore<Preferences> {
        override val data = MutableStateFlow(emptyPreferences())
        var onceWritten: suspend () -> Unit = {}

        override suspend fun updateData(transform: suspend (t: Preferences) -> Preferences) = transform(data.value).also {
            data.value = it
            onceWritten()
        }
    }

    private inner class App(private val test: TestScope, code: Long = 1060) {
        val github = Github(code)
        val phone = Phone()
        var clock = 100 * DAY
        val store = Store()
        var updater = start()
            private set

        /** The process starts, over what the phone kept. */
        private fun start() = Updater(github, phone, UpdateMemory(store), UpdateFiles(temp.root, main.dispatcher), test.backgroundScope) { clock }.also {
            it.start()
            test.runCurrent()
        }

        fun restart() {
            updater = start()
        }

        val state get() = updater.state.value!!
        val update get() = state.update
        val files get() = temp.root.list()!!.size

        fun job() = then { test.backgroundScope.launch { updater.byItself() } }

        fun opens() = then {
            phone.moment = phone.moment.copy(awayMs = null)
            phone.inFront.value = true
        }

        fun leaves() = then {
            phone.moment = phone.moment.copy(awayMs = 0)
            phone.inFront.value = false
        }

        /** The person leaves the app, and the job that was asked for then comes. */
        fun leavesForAWhile() {
            leaves()
            phone.moment = phone.moment.copy(awayMs = Updater.AWAY_MS + 30_000)
            clock += Updater.AWAY_MS + 30_000
            job()
        }

        fun taps() = then { updater.proceed() }

        fun then(act: () -> Unit) {
            act()
            test.runCurrent()
        }
    }

    private val new = NewVersion(1060, 21)

    private fun test(act: suspend TestScope.() -> Unit) = runTest(main.dispatcher, testBody = act)

    @Test
    fun aNewVersionInstallsWhileNobodyIsThere() = test {
        val app = App(this)
        app.job()
        assertEquals(listOf(1060L), app.phone.given)
        assertEquals(Update.Installing(new), app.update)

        app.phone.installed = 1060
        app.restart()
        assertEquals(Update.UpToDate, app.update)
        assertEquals("the download is gone", 0, app.files)
        app.clock += DAY
        app.job()
        assertEquals("it does not come twice", listOf(1060L), app.phone.given)
    }

    @Test
    fun theSameVersionIsNoUpdate() = test {
        val app = App(this, code = 1000)
        app.job()
        assertEquals(Update.UpToDate, app.update)
        assertEquals(0, app.github.downloads)
    }

    @Test
    fun anOlderVersionIsNoUpdate() = test {
        val app = App(this, code = 999)
        app.job()
        app.taps()
        assertEquals(Update.UpToDate, app.update)
        assertEquals(0, app.github.downloads)
    }

    @Test
    fun itWaitsWhileTheAppIsUsed() = test {
        val app = App(this)
        app.opens()
        assertEquals(Update.Ready(new, byHand = false), app.update)
        app.job()
        assertEquals("the app is in front", emptyList<Long>(), app.phone.given)

        app.leaves()
        assertEquals("a job comes back for it", 1, app.phone.comebacks)
        app.job()
        assertEquals("the person may be back in a moment", emptyList<Long>(), app.phone.given)
        app.leavesForAWhile()
        assertEquals(listOf(1060L), app.phone.given)
    }

    @Test
    fun itLetsGoWhenThePersonIsBackAtTheLastMoment() = test {
        val app = App(this)
        app.phone.whileStaging = { app.phone.moment = app.phone.moment.copy(awayMs = null) }
        app.job()
        assertEquals(emptyList<Long>(), app.phone.given)
        assertNull("no copy stays with Android", app.phone.staged)
        assertEquals("it still installs by itself later", Update.Ready(new, byHand = false), app.update)
        app.phone.whileStaging = {}
        app.leavesForAWhile()
        assertEquals(listOf(1060L), app.phone.given)
    }

    @Test
    fun itLetsGoWhenThePersonIsBackWhileItWritesDownTheAttempt() = test {
        val app = App(this)
        app.phone.whileStaging = { app.store.onceWritten = { app.phone.moment = app.phone.moment.copy(awayMs = null) } }
        app.job()
        assertEquals(emptyList<Long>(), app.phone.given)
        assertEquals("it does not count as an attempt", Update.Ready(new, byHand = false), app.update)
    }

    @Test
    fun aJobThatIsStoppedAtTheLastMomentLeavesNoAttemptBehind() = test {
        val app = App(this)
        lateinit var job: Job
        app.phone.whileStaging = {
            app.store.onceWritten = {
                app.phone.moment = app.phone.moment.copy(awayMs = null)
                job.cancel()
                yield()
            }
        }
        // It would run before launch gives it back, and nobody could stop it.
        job = backgroundScope.launch(start = CoroutineStart.LAZY) { app.updater.byItself() }
        job.start()
        runCurrent()
        assertEquals(emptyList<Long>(), app.phone.given)
        assertNull("no copy stays with Android", app.phone.staged)
        app.phone.whileStaging = {}
        app.store.onceWritten = {}
        app.leavesForAWhile()
        assertEquals(listOf(1060L), app.phone.given)
    }

    @Test
    fun aJobComesBackForACopyThatSomebodyLookedInOn() = test {
        val app = App(this)
        val copied = CompletableDeferred<Unit>()
        app.phone.whileStaging = { copied.await() }
        app.job()
        app.opens()
        app.leaves()
        assertEquals(1, app.phone.comebacks)
        app.then { copied.complete(Unit) }
        assertEquals("the person may be back in a moment", emptyList<Long>(), app.phone.given)
        app.leavesForAWhile()
        assertEquals(listOf(1060L), app.phone.given)
    }

    @Test
    fun itWaitsForWhatIsOnItsWay() = test {
        val app = App(this)
        app.phone.moment = app.phone.moment.copy(unfinished = true)
        app.job()
        assertEquals(Update.Ready(new, byHand = false), app.update)
        assertEquals(emptyList<Long>(), app.phone.given)
        app.phone.moment = app.phone.moment.copy(unfinished = false)
        app.job()
        assertEquals(listOf(1060L), app.phone.given)
    }

    /** Android takes the notifications of an app away with an update. */
    @Test
    fun itLeavesNotificationsToBeSeenForADay() = test {
        val app = App(this)
        app.phone.moment = app.phone.moment.copy(noticesUp = true)
        app.job()
        assertEquals(emptyList<Long>(), app.phone.given)
        app.phone.moment = app.phone.moment.copy(installedForMs = DAY)
        app.job()
        assertEquals(listOf(1060L), app.phone.given)
    }

    @Test
    fun mobileDataIsUsedOnlyAfterATap() = test {
        val app = App(this)
        app.phone.moment = app.phone.moment.copy(unmetered = false)
        app.opens()
        app.job()
        assertEquals(0, app.github.looks)
        assertEquals(Update.NotLooked, app.update)

        app.taps()
        assertEquals("the size comes first", Update.Found(new, byHand = false), app.update)
        assertEquals(0, app.github.downloads)
        app.taps()
        assertEquals(Update.Ready(new, byHand = false), app.update)
        app.taps()
        assertEquals(listOf(1060L), app.phone.given)
    }

    @Test
    fun aNewerVersionThanTheOneTappedOnShowsItsSizeFirst() = test {
        val app = App(this)
        app.phone.moment = app.phone.moment.copy(unmetered = false)
        app.opens()
        app.taps()
        app.github.publish(1061)
        app.taps()
        assertEquals(Update.Found(NewVersion(1061, 21), byHand = false), app.update)
        assertEquals(0, app.github.downloads)
    }

    @Test
    fun aWifiThatGoesWhileItLooksIsNotReplacedByMobileData() = test {
        val app = App(this)
        app.github.whileLooking = { app.phone.moment = app.phone.moment.copy(unmetered = false) }
        app.job()
        assertEquals(Update.Found(new, byHand = false), app.update)
        assertEquals(0, app.github.downloads)
    }

    @Test
    fun aTapOnWifiFetchesWhatItFinds() = test {
        val app = App(this, code = 1000)
        app.opens()
        app.github.publish(1060)
        app.taps()
        assertEquals(Update.Ready(new, byHand = false), app.update)
    }

    @Test
    fun aSecondTapDoesNotInstallTwice() = test {
        val app = App(this)
        app.opens()
        app.then {
            app.updater.proceed()
            app.updater.proceed()
        }
        assertEquals(listOf(1060L), app.phone.given)
    }

    @Test
    fun aHalfPublishedVersionIsTriedAgainLater() = test {
        val app = App(this)
        val whole = app.github.file
        app.github.file = "the app before".toByteArray()
        app.job()
        assertEquals("it says nothing about it", Update.Found(new, byHand = false), app.update)
        assertEquals("nothing piles up", 0, app.files)

        app.github.file = whole
        app.job()
        assertEquals("not at once", 1, app.github.downloads)
        app.clock += HOUR
        app.job()
        assertEquals(listOf(1060L), app.phone.given)
    }

    @Test
    fun aTapOnAHalfPublishedVersionSaysSo() = test {
        val app = App(this)
        app.opens()
        app.leaves()
        app.github.publish(1061)
        app.github.file = "the app before it".toByteArray()
        app.clock += HOUR
        app.job()
        app.taps()
        assertEquals(Update.Failed(NewVersion(1061, 21), Why.HalfPublished), app.update)
        app.job()
        assertEquals(Update.Found(NewVersion(1061, 21), byHand = false), app.update)
    }

    @Test
    fun aMissingDescriptionIsNoNews() = test {
        val app = App(this)
        app.github.silent = UpdateFeed.NotThere()
        app.job()
        assertEquals(Update.NotLooked, app.update)
        app.taps()
        assertEquals(Update.Failed(null, Why.HalfPublished), app.update)
        app.github.silent = IOException("no route to host")
        app.taps()
        assertEquals(Update.Failed(null, Why.Unreachable), app.update)
        app.github.silent = null
        app.taps()
        assertEquals(Update.Ready(new, byHand = false), app.update)
    }

    @Test
    fun aFileThatIsNotThisAppIsNeverGivenToAndroid() = test {
        val app = App(this)
        app.phone.ours = false
        app.job()
        assertEquals(Update.Failed(new, Why.WrongFile), app.update)
        assertEquals(0, app.files)
        app.clock += DAY
        app.job()
        assertEquals("it is not fetched again by itself", 1, app.github.downloads)
        assertNotNull("Home says so", app.state.note)

        app.phone.ours = true
        app.taps()
        assertEquals("the person can try", Update.Ready(new, byHand = false), app.update)
        assertEquals(emptyList<Long>(), app.phone.given)
    }

    @Test
    fun aVersionAndroidRefusedIsOnlyTriedAgainByHand() = test {
        val app = App(this)
        app.job()
        app.then { app.updater.ended(Why.Refused) }
        assertEquals(Update.Failed(new, Why.Refused), app.update)
        repeat(3) {
            app.clock += DAY
            app.restart()
            app.job()
        }
        assertEquals(listOf(1060L), app.phone.given)
        assertEquals(Update.Failed(new, Why.Refused), app.update)
        app.taps()
        assertEquals(listOf(1060L, 1060L), app.phone.given)

        app.then { app.updater.ended(Why.Refused) }
        app.github.publish(1061)
        app.clock += DAY
        app.job()
        assertEquals("the next one is a new try", listOf(1060L, 1060L, 1061L), app.phone.given)
    }

    /** The app ended after Android had the file, and Android never said why it is not there. */
    @Test
    fun aVersionThatCameToNothingIsOnlyTriedAgainByHand() = test {
        val app = App(this)
        app.job()
        app.restart()
        assertEquals(Update.Ready(new, byHand = true), app.update)
        app.job()
        assertEquals(listOf(1060L), app.phone.given)
    }

    @Test
    fun withoutPermissionItOnlySaysThatThereIsAVersion() = test {
        val app = App(this)
        app.phone.moment = app.phone.moment.copy(mayInstall = false)
        app.job()
        assertEquals(Update.NeedsPermission(new), app.update)
        assertEquals("28 MB for nothing", 0, app.github.downloads)
        assertEquals(Update.NeedsPermission(new), app.state.note)

        app.phone.moment = app.phone.moment.copy(mayInstall = true)
        app.opens()
        assertEquals("it comes as the person is back from Android's page", Update.Ready(new, byHand = false), app.update)
        assertNull(app.state.note)
    }

    @Test
    fun aNotePutAwayComesBackOnlyForTheNextVersion() = test {
        val app = App(this)
        app.phone.moment = app.phone.moment.copy(mayInstall = false)
        app.job()
        app.then { app.updater.putAway(new) }
        app.restart()
        app.clock += HOUR
        app.job()
        assertNull(app.state.note)
        app.github.publish(1061)
        app.clock += HOUR
        app.job()
        assertEquals(1061L, app.state.note?.version?.code)
    }

    @Test
    fun switchedOffNothingHappensByItself() = test {
        val app = App(this)
        app.then { app.updater.setAutomatic(false) }
        assertEquals(false, app.phone.planned)
        app.opens()
        app.leavesForAWhile()
        assertEquals(0, app.github.looks)

        app.taps()
        assertEquals(Update.Found(new, byHand = true), app.update)
        app.taps()
        assertEquals(Update.Ready(new, byHand = true), app.update)
        app.leavesForAWhile()
        assertEquals(emptyList<Long>(), app.phone.given)
        assertNull("and Home says nothing", app.state.note)

        app.then { app.updater.setAutomatic(true) }
        assertEquals(true, app.phone.planned)
        assertEquals(listOf(1060L), app.phone.given)
    }

    @Test
    fun anOlderAndroidWaitsForATap() = test {
        val app = App(this)
        app.phone.asksEachTime = true
        app.job()
        assertEquals(Update.Ready(new, byHand = true), app.update)
        assertEquals(emptyList<Long>(), app.phone.given)
        assertEquals(Update.Ready(new, byHand = true), app.state.note)
        app.taps()
        assertEquals(listOf(1060L), app.phone.given)
        app.then { app.updater.ended(null) }
        assertEquals("the person said no to Android", Update.Ready(new, byHand = true), app.update)
    }

    @Test
    fun itLooksAtMostOnceAnHour() = test {
        val app = App(this, code = 1000)
        repeat(5) {
            app.opens()
            app.leaves()
        }
        assertEquals(1, app.github.looks)
        app.clock += HOUR
        app.opens()
        assertEquals(2, app.github.looks)
    }

    @Test
    fun anAnswerThatIsOldIsNotUpToDate() = test {
        val app = App(this, code = 1000)
        app.job()
        assertEquals(Update.UpToDate, app.update)
        app.github.silent = IOException("no route to host")
        app.clock += 2 * DAY
        app.job()
        assertEquals(Update.NotLooked, app.update)
    }

    @Test
    fun aJobComesBackForADownloadThePersonWalkedAwayFrom() = test {
        val app = App(this)
        app.github.slow = true
        app.opens()
        app.leaves()
        assertEquals(Update.Downloading(new), app.update)
        assertEquals(1, app.phone.comebacks)
    }

    @Test
    fun aPlanThatAndroidDroppedIsMadeAgainAsThePersonLeaves() = test {
        val app = App(this, code = 1000)
        app.opens()
        app.phone.planned = false
        app.leaves()
        assertEquals(true, app.phone.planned)
        app.then { app.updater.setAutomatic(false) }
        app.opens()
        app.leaves()
        assertEquals("switched off stays off", false, app.phone.planned)
    }

    @Test
    fun aDownloadThatIsStoppedLeavesNothing() = test {
        val app = App(this)
        app.github.slow = true
        val job = backgroundScope.launch { app.updater.byItself() }
        runCurrent()
        assertEquals(Update.Downloading(new), app.update)
        assertEquals(1, app.files)
        job.cancel()
        runCurrent()
        assertEquals(Update.Found(new, byHand = false), app.update)
        assertEquals(0, app.files)
        app.github.slow = false
        app.job()
        assertEquals("the next job does not wait an hour", listOf(1060L), app.phone.given)
    }

    private companion object {
        const val HOUR = 60 * 60_000L
        const val DAY = 24 * HOUR
    }
}
