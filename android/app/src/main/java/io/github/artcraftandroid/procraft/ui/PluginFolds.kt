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
import io.github.artcraftandroid.procraft.core.PluginInfo

/** Whether plugin [p] has anything of its own to unfold on its card: settings, or something it does when tapped. */
fun pluginHasSettings(p: PluginInfo): Boolean = p.controls.isNotEmpty() || p.top.isNotEmpty() || p.features.isNotEmpty() || p.actions.isNotEmpty()

/** Whether they can be unfolded now: while it is on, and nothing is the matter with it. */
fun pluginSettingsOpen(p: PluginInfo): Boolean = p.on && p.problem == null && pluginHasSettings(p)

/** Which plugins' settings are unfolded on their cards: none as the list opens, nor one just switched on. */
@Stable
class PluginFolds {
    private var unfolded by mutableStateOf(emptySet<String>())

    /** Whether plugin [p]'s settings show. */
    fun shows(p: PluginInfo): Boolean = p.id in unfolded && pluginSettingsOpen(p)

    /** Its settings unfolded, or folded again; nothing while they can't be. */
    fun flip(p: PluginInfo) {
        if (pluginSettingsOpen(p)) unfolded = if (p.id in unfolded) unfolded - p.id else unfolded + p.id
    }

    /** Folded: as its switch is flipped, or it goes. */
    fun fold(id: String) {
        unfolded = unfolded - id
    }
}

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
