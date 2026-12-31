package dev.usetroupe.android.core.design.sheet

import androidx.compose.runtime.Composable

/**
 * A window over the whole screen for one sheet, which draws its own scrim: for a sheet asked for by a small
 * part at the edge of a layout, with no `SheetLayer` round it.
 *
 * @param onDismiss the system's Back, when nothing in the sheet takes it
 */
@Composable
expect fun SheetWindow(onDismiss: () -> Unit, content: @Composable () -> Unit)
