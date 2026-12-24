package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.collapse
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.expand
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.PluginInfo
import io.github.artcraftandroid.procraft.core.PluginSource
import io.github.artcraftandroid.procraft.tr

/**
 * A plugin's card: its [head] (its name and words), what else it has to say ([more]: a known update), then its foot, a
 * trash button that removes it ([onRemove], which asks), its switch ([onSwitch]) and a gear that unfolds its [settings]
 * under them ([folds]). The switch opens them as it turns the plugin on and closes them as it turns it off; the gear works either way.
 */
@Composable
internal fun PluginCardFrame(
    plugin: PluginInfo,
    folds: PluginFolds,
    modifier: Modifier = Modifier,
    onSwitch: (Boolean) -> Unit,
    onRemove: () -> Unit,
    head: @Composable () -> Unit,
    more: @Composable ColumnScope.() -> Unit = {},
    settings: @Composable ColumnScope.(PluginInfo) -> Unit,
) {
    val shown = folds.shows(plugin)
    Column(modifier.fillMaxWidth().clip(RoundedCornerShape(22.dp)).background(Pc.ActionsGroup)) {
        head()
        more()
        Row(Modifier.fillMaxWidth().height(FootHeight).padding(start = FootStart, end = FootEnd, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            // one of the app's own parts can't go
            if (plugin.source == PluginSource.FILE) FootButton(PcIcons.CardTrash, tr("Remove"), onClick = onRemove)
            Spacer(Modifier.weight(1f))
            // (kept off by Restricted mode, which its card says, it can't be flipped)
            val able = !plugin.heldBack
            Box(
                Modifier.size(75.dp, 44.dp).semantics { contentDescription = plugin.name }
                    .toggleable(plugin.on, enabled = able, role = Role.Switch) { on ->
                        folds.switched(plugin, on)
                        onSwitch(on)
                    },
                contentAlignment = Alignment.Center,
            ) { Switch(plugin.on, able) }
            // (its place kept where a plugin has none, so the cards' switches stand in line)
            if (pluginHasSettings(plugin)) FootButton(PcIcons.Gear, tr("Settings"), chosen = shown) { folds.flip(plugin) }
            else Spacer(Modifier.size(44.dp))
        }
        Folding(shown, plugin, settings)
    }
}

private val FootHeight = 50.dp

/** A button at a card's foot, 44 across: [icon] in the accent while what it opens is [chosen] (null: it opens nothing). */
@Composable
private fun FootButton(icon: ImageVector, label: String, chosen: Boolean? = null, onClick: () -> Unit) {
    Box(
        Modifier.size(44.dp).semantics {
            // said as open or closed by a screen reader
            if (chosen == true) collapse { onClick(); true }
            if (chosen == false) expand { onClick(); true }
        }.clickable(role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = label, tint = if (chosen == true) Pc.Accent else Pc.ActionsRow, modifier = Modifier.size(24.dp))
    }
}

/** One of a plugin's actions on its card: its words in blue, run when tapped; faint and not to be tapped while its plugin doesn't run ([enabled]). */
@Composable
internal fun PluginActionRow(label: String, enabled: Boolean = true, onClick: () -> Unit) {
    Box(
        Modifier.fillMaxWidth().height(44.dp).clickable(enabled = enabled, onClick = onClick).padding(horizontal = 16.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(label, color = if (enabled) Pc.Accent else Pc.Accent.copy(alpha = 0.4f), fontSize = 17.sp, maxLines = 1)
    }
}
