package dev.usetroupe.android.benchmark

import android.os.SystemClock
import androidx.benchmark.macro.MacrobenchmarkScope
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.Until
import java.io.File
import java.util.regex.Pattern

/**
 * The user journeys the baseline profile generator and the macrobenchmarks share. They drive the
 * `benchmarkStaging` / `nonMinifiedStaging` app, whose in-app host serves the chats named here
 * (`app/src/fakeHost/.../bench/BenchFixture.kt`).
 */
object Bench {
    /** The staging application id; the benchmark build types keep its `.staging` suffix. */
    const val PACKAGE = "dev.usetroupe.android.staging"

    /** About 600 transcript items in its first page, plus a live turn. */
    const val LONG_CHAT = "Benchmark: long transcript"

    /** A 50-message tail and exactly three older pages. */
    const val PAGED_CHAT = "Benchmark: paged history"

    /** The last line of the long chat's live reply: the transcript drew at its live edge. */
    const val LONG_CHAT_READY = "measure the frame time while paging"

    /** In every turn summary of the generated history. */
    const val PAGED_CHAT_READY = "tests pass"

    /** The first row once the host reports the start of the log. An older base floats it over the rows. */
    const val START_OF_CHAT = "Start of this chat"

    const val OLDER_PAGES = 3
}

/**
 * The shell is drawn: Home's computer chip ("Computer <name>, <status>, switch computer"). The
 * perf gate runs this harness against the base commit's app too, which may still have the drawer
 * shell and its menu button, so either one counts until the base has Home.
 */
private val HOME = Pattern.compile(".*switch computer")
private val MENU = Pattern.compile("Open menu.*")

/** A chat on screen: a cold start puts the last chat back, and Home is one Back below it. */
private const val CHAT_MORE = "More options"
private const val CHAT_BACK = "Back"
private val DRAWN = Pattern.compile(".*switch computer|Open menu.*|$CHAT_MORE")

/** A fresh process on the shell: home first, so the launch is a new task like a tap on the icon. */
fun MacrobenchmarkScope.startFresh() {
    killProcess()
    pressHome()
    startActivityAndWait()
    waitForShell()
}

/**
 * Cold or warm start has drawn the shell, and the chat list is reachable: Home, the drawer's menu
 * button, or a chat whose Back leads to Home.
 */
fun MacrobenchmarkScope.waitForShell() {
    ensure(device.wait(Until.hasObject(By.desc(DRAWN)), 20_000L)) { "The shell never drew." }
    if (device.hasObject(By.desc(HOME)) || device.hasObject(By.desc(MENU))) return
    device.findObject(By.desc(CHAT_BACK))?.click()
    ensure(device.wait(Until.hasObject(By.desc(HOME)), 10_000L)) { "Back from the chat never reached Home." }
}

/** Opens [title] from Home (or the drawer on an older base) and waits until [readyText] shows in the transcript. */
fun MacrobenchmarkScope.openChat(title: String, readyText: String) {
    waitForShell()
    device.findObject(By.desc(MENU))?.click()
    val row = By.desc(Pattern.compile(Pattern.quote(title) + ".*"))
    val listed = device.wait(Until.hasObject(row), 10_000L) || device.wait(Until.hasObject(By.text(title)), 2_000L)
    ensure(listed) { "\"$title\" is not in the chat list." }
    (device.findObject(row) ?: device.findObject(By.text(title))).click()
    ensure(device.wait(Until.hasObject(By.textContains(readyText)), 20_000L)) { "\"$title\" never drew its transcript." }
}

/** Leaves the chat with its Back arrow and waits for Home. */
fun MacrobenchmarkScope.backToHome() {
    val back = device.findObject(By.desc(CHAT_BACK))
    ensure(back != null) { "The chat has no Back." }
    back.click()
    ensure(device.wait(Until.hasObject(By.desc(HOME)), 10_000L)) { "Back never reached Home." }
}

/**
 * Plays animations at their real speed, or removes them. The perf emulator boots with them removed,
 * so the journeys that measure a screen transition turn them on and put them back.
 */
fun animations(on: Boolean) {
    val device = UiDevice.getInstance(InstrumentationRegistry.getInstrumentation())
    listOf("animator_duration_scale", "transition_animation_scale", "window_animation_scale").forEach {
        device.executeShellCommand("settings put global $it ${if (on) 1 else 0}")
    }
}

/**
 * Fails the journey with the screen it was on: the window hierarchy and a screenshot land in the
 * test's additional output (pulled into `build/outputs/androidTest-results`).
 */
private fun MacrobenchmarkScope.ensure(ok: Boolean, what: () -> String) {
    if (ok) return
    val dir = InstrumentationRegistry.getArguments().getString("additionalTestOutputDir")?.let(::File)
    if (dir != null) {
        val name = "journey-failure-${System.currentTimeMillis()}"
        runCatching { device.dumpWindowHierarchy(File(dir, "$name.xml")) }
        runCatching { device.takeScreenshot(File(dir, "$name.png")) }
    }
    error(what())
}

/**
 * Flings the transcript [times] times: toward older rows (finger down) or back toward the live
 * edge. Each fling gets time to settle so its frames land in the trace.
 */
fun MacrobenchmarkScope.flingTranscript(times: Int, towardOlder: Boolean) {
    repeat(times) { fling(towardOlder, from = 0.3, to = 0.7, steps = FLING_STEPS) }
}

/**
 * Flings toward older rows until the start of the chat shows: every older page the
 * chat has loads on the way. The flings are long (most of the screen) because the list keeps
 * the reading position when a page lands, so each page is scrolled through, not skipped.
 * With [required], running out of flings fails the journey with a screenshot.
 */
fun MacrobenchmarkScope.loadAllOlderPages(required: Boolean, maxFlings: Int = 300) {
    repeat(maxFlings) {
        if (device.hasObject(By.text(Bench.START_OF_CHAT))) return
        fling(towardOlder = true, from = 0.15, to = 0.85, steps = 3)
    }
    if (required) ensure(device.hasObject(By.text(Bench.START_OF_CHAT))) { "The ${Bench.OLDER_PAGES} older pages never ran out." }
}

private fun MacrobenchmarkScope.fling(towardOlder: Boolean, from: Double, to: Double, steps: Int) {
    val x = device.displayWidth / 2
    val upper = (device.displayHeight * from).toInt()
    val lower = (device.displayHeight * to).toInt()
    if (towardOlder) device.swipe(x, upper, x, lower, steps) else device.swipe(x, lower, x, upper, steps)
    SystemClock.sleep(SETTLE_MS)
}

/** Five 5 ms steps: a fast flick, not a drag. */
private const val FLING_STEPS = 5
private const val SETTLE_MS = 500L
