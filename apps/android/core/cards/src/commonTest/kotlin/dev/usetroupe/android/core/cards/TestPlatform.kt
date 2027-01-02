package dev.usetroupe.android.core.cards

import kotlin.time.Duration

/** The text of [file] in `fixtures/`. */
expect fun readFixture(file: String): String

/** Every file in `fixtures/`, by its path there. */
expect fun fixtureFiles(): List<String>

/** Runs [work] on a thread with half a megabyte of stack, the least a phone gives one. */
expect fun onSmallStack(work: () -> Unit)

/** Where the numbers of a run belong. */
expect val platformName: String

/** The longest a hostile card may take here. The engine counts its work, so this only finds one that is not counted. */
expect val hostileLimit: Duration
