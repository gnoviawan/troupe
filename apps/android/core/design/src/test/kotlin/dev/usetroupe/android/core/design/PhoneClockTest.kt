package dev.usetroupe.android.core.design

import android.content.Context
import android.provider.Settings
import java.time.ZoneOffset
import java.time.ZonedDateTime
import java.util.Locale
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

    private fun written(setting: String, hour: Int): String {
        Settings.System.putString(phone.contentResolver, Settings.System.TIME_12_24, setting)
        PhoneClock.read(phone)
        return clockTime(ZonedDateTime.of(2026, 12, 20, hour, 5, 0, 0, ZoneOffset.UTC), Locale.US)
    }

    @Test
    fun timesFollowThePhonesSetting() {
        assertEquals("2:05 PM", written("12", 14))
        assertEquals("9:05 AM", written("12", 9))
        assertEquals("14:05", written("24", 14))
        assertEquals("09:05", written("24", 9))
    }
}
