package io.github.artcraftandroid.procraft.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.PluginInfo

/** Whether plugin [p] has anything of its own to unfold on its card: settings, or something it does when tapped. */
fun pluginHasSettings(p: PluginInfo): Boolean = p.controls.isNotEmpty() || p.top.isNotEmpty() || p.features.isNotEmpty() || p.actions.isNotEmpty()

/** Whether what plugin [p] does when tapped can be: while it is on, and nothing is the matter with it. Its settings can be unfolded and set all the same. */
fun pluginActs(p: PluginInfo): Boolean = p.on && p.problem == null

/** Which plugins' settings are unfolded on their cards: none as the list opens; one's own open as it is switched on and close as it is switched off, and its gear opens and closes them whenever it is tapped. */
@Stable
class PluginFolds {
    private var unfolded by mutableStateOf(emptySet<String>())

    /** Whether plugin [p]'s settings show. */
    fun shows(p: PluginInfo): Boolean = p.id in unfolded && pluginHasSettings(p)

    /** Its settings unfolded, or folded again; nothing for one with none. */
    fun flip(p: PluginInfo) {
        if (pluginHasSettings(p)) unfolded = if (p.id in unfolded) unfolded - p.id else unfolded + p.id
    }

    /** It was switched [on] or off: its settings open with it, and close with it (those it has only once it runs, as they come). */
    fun switched(p: PluginInfo, on: Boolean) {
        unfolded = if (on) unfolded + p.id else unfolded - p.id
    }
}

/** How far in from a card's edges its words are, and how much of a foot's button is around its picture on each side. */
private val CardInset = 16.dp
private val AroundPicture = 10.dp

/**
 * How far in from a card's edges its foot starts and ends, on the tablet's cards and the phone's: the bin's picture (its
 * ink 3 into its 24) starting where the card's words do, the gear's (2.5 from its end) ending as far from the other edge.
 */
internal val FootStart = CardInset - AroundPicture - 3.dp
internal val FootEnd = CardInset - AroundPicture - 2.5.dp

/** How long a card's rows take to fold or unfold (ms), easing in and out: as the bars do to hide and show. */
internal const val FOLD_MS = 300

private fun <T> folding(): FiniteAnimationSpec<T> = tween(FOLD_MS, easing = CubicBezierEasing(0.42f, 0f, 0.58f, 1f))

/** The rows [content] has for [what] while [shown], unfolding and folding away smoothly: as they last were while they go. */
@Composable
internal fun <T> Folding(shown: Boolean, what: T, content: @Composable ColumnScope.(T) -> Unit) {
    val last = remember { arrayListOf(what) }
    if (shown) last[0] = what
    AnimatedVisibility(shown, enter = expandVertically(folding()) + fadeIn(folding()), exit = shrinkVertically(folding()) + fadeOut(folding())) {
        Column(Modifier.fillMaxWidth()) { content(last[0]) }
    }
}
