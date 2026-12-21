package io.github.artcraftandroid.procraft.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.unit.IntOffset
import io.github.artcraftandroid.procraft.tr

/**
 * Which of a palette's swatches was held last, and whether its menu is open (a menu closing still
 * shows).
 */
@Stable
internal class HeldSwatch {
    var slot by mutableStateOf<Int?>(null)
        private set
    var open by mutableStateOf(false)
        private set

    fun hold(slot: Int) {
        this.slot = slot
        open = true
    }

    fun close() {
        open = false
    }
}

/**
 * The menu of the swatch at [slot] while it is the one [held], over the swatch: the colour in use put
 * there in its place ([onSet]), or the swatch cleared ([onClear]).
 */
@Composable
internal fun SwatchMenu(held: HeldSwatch, slot: Int, onSet: () -> Unit, onClear: () -> Unit) {
    if (held.slot != slot) return
    val place = MenuPlace { a, size -> IntOffset(a.center.x - size.width / 2, a.top - size.height) }
    LibraryMenu(held.open, TransformOrigin(0.5f, 1f), place, onDismiss = { held.close() }, overPanel = true) {
        SwatchMenuRows(held, onSet, onClear)
    }
}

@Composable
internal fun SwatchMenuRows(held: HeldSwatch, onSet: () -> Unit, onClear: () -> Unit) {
    MenuItem(PcIcons.MenuCheckCircle, tr("Set to current color")) {
        held.close()
        onSet()
    }
    MenuItem(PcIcons.MenuTrash, tr("Clear"), Pc.MenuDanger) {
        held.close()
        onClear()
    }
}
