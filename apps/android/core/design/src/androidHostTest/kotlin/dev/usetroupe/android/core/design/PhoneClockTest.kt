package dev.usetroupe.android.core.design

import android.content.Context
import android.provider.Settings
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

@RunWith(RobolectricTestRunner::class)
class PhoneClockTest {
    private val phone: Context = RuntimeEnvironment.getApplication()

    @After
    fun tearDown() = PhoneClock.set(hours24 = true)

    private fun hours24(setting: String): Boolean {
        Settings.System.putString(phone.contentResolver, Settings.System.TIME_12_24, setting)
        PhoneClock.read(phone)
        return PhoneClock.hours24.value
    }

    @Test
    fun theClockFollowsThePhonesSetting() {
        assertEquals(false, hours24("12"))
        assertEquals(true, hours24("24"))
    }
}
