package dev.usetroupe.android.updates

import android.app.job.JobScheduler
import android.content.pm.PackageInfo
import android.content.pm.Signature
import androidx.core.content.getSystemService
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf

@Suppress("DEPRECATION")
@RunWith(RobolectricTestRunner::class)
class AndroidPhoneTest {
    private val app = RuntimeEnvironment.getApplication()
    private val ours = arrayOf(Signature("aa"))
    private val apk = File(app.cacheDir, "new.apk")

    init {
        shadowOf(app.packageManager).getInternalMutablePackageInfo(app.packageName).apply {
            versionCode = 1000
            signatures = ours
        }
    }

    private fun accepts(name: String = app.packageName, code: Int = 1060, said: Long = 1060, signed: Array<Signature>? = ours): Boolean {
        val info = PackageInfo().apply {
            packageName = name
            versionCode = code
            signatures = signed
        }
        shadowOf(app.packageManager).setPackageArchiveInfo(apk.path, info)
        return runBlocking { AndroidPhone(app) { false }.accepts(apk, Release(said, 1, "")) }
    }

    @Test
    fun onlyANewerVersionOfThisAppWithItsKeyIsAccepted() {
        assertTrue(accepts())
        assertFalse("another app", accepts(name = "com.example"))
        assertFalse("not the version it was said to be", accepts(code = 1059))
        assertFalse("the version that runs", accepts(code = 1000, said = 1000))
        assertFalse("an older one", accepts(code = 999, said = 999))
        assertFalse("another key", accepts(signed = arrayOf(Signature("bb"))))
        assertFalse("one more key", accepts(signed = ours + Signature("bb")))
        assertFalse("no key", accepts(signed = null))
        shadowOf(app.packageManager).setPackageArchiveInfo(apk.path, null)
        assertFalse("no app at all", runBlocking { AndroidPhone(app) { false }.accepts(apk, Release(1060, 1, "")) })
    }

    @Test
    fun theLookIsPlannedOnceAndStopsWhenItIsSwitchedOff() {
        val jobs = app.getSystemService<JobScheduler>()!!
        val phone = AndroidPhone(app) { false }
        phone.plan(true)
        phone.plan(true)
        val look = jobs.allPendingJobs.single()
        assertTrue(look.isPeriodic)
        assertTrue("it is there after the phone was off", look.isPersisted)
        phone.comeBack()
        phone.comeBack()
        assertEquals(2, jobs.allPendingJobs.size)
        phone.plan(false)
        assertEquals(0, jobs.allPendingJobs.size)
    }
}
