package dev.usetroupe.android.nav

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf

private val LocalPages = staticCompositionLocalOf { }

/**
 * Keeps the composition locals of [pages] to themselves. When a page leaves, Compose 1.13.1 goes on with
 * that page's locals for what is composed after it in the same place. The sheets of the app then collected
 * their state with the lifecycle of a page that was gone, and never opened again. A provider ends that.
 * Fixed in Compose 1.14: `PageLocalsTest` says when this can go.
 */
@Composable
internal fun OwnLocals(pages: @Composable () -> Unit) = CompositionLocalProvider(LocalPages provides Unit, content = pages)
