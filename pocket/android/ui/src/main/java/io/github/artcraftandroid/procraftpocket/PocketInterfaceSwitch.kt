package io.github.artcraftandroid.procraftpocket

import androidx.compose.runtime.staticCompositionLocalOf
import io.github.artcraftandroid.procraft.localized
import io.github.artcraftandroid.procraft.tr

/**
 * The app's switch to its other interface (Prefs' Pocket / Full), given by an app that carries both:
 * it hears the folder of the artwork that was open (left saved first), none if the gallery showed.
 * None given (an app with only this interface), Prefs has no such row.
 */
val LocalInterfaceSwitch = staticCompositionLocalOf<((String?) -> Unit)?> { null }

/** The app's log handed on (Help's Share log), given by an app that keeps one; none given, Help has no such row. */
val LocalShareLog = staticCompositionLocalOf<(() -> Unit)?> { null }

/** The interfaces Prefs' row names, this one first. */
val INTERFACE_CHOICES by localized { listOf("Pocket", tr("Full")) }

/** The interface shown, as Prefs' row has it chosen: this one. */
const val INTERFACE_SHOWN = 0

/** Whether picking [index] on Prefs' row leaves for the other interface (picking this one does nothing). */
fun interfaceSwitchPicked(index: Int): Boolean = index in INTERFACE_CHOICES.indices && index != INTERFACE_SHOWN
