package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.tr

/**
 * A palette card's header, docked or [floating] (a little larger, as measured): the tick when it is the active one
 * ([isDefault]), its name, then its "..." ([menu]). A tap on the name renames it in place ([onTap]; while [renaming],
 * the name typed over, all of it chosen, kept at the keyboard's return or as it loses focus: [onRenamed]); the panel
 * floating had no way to (a tablet's palettes, both views).
 */
@Composable
internal fun PaletteHeader(name: String, isDefault: Boolean, floating: Boolean, renaming: Boolean, onTap: () -> Unit, onRenamed: (String) -> Unit, menu: @Composable () -> Unit) {
    Row(Modifier.fillMaxWidth().height(44.dp), verticalAlignment = Alignment.CenterVertically) {
        if (isDefault) {
            Box(
                Modifier.padding(start = if (floating) 8.5.dp else 11.5.dp).size(if (floating) 21.dp else 20.dp).clip(CircleShape).background(Pc.Accent),
                contentAlignment = Alignment.Center,
            ) {
                Icon(PcIcons.Tick, contentDescription = tr("Default"), tint = Color.White, modifier = Modifier.size(if (floating) 13.dp else 14.dp))
            }
        }
        val size = if (floating) 15.sp else 14.sp
        Box(Modifier.weight(1f).padding(start = if (!isDefault) 12.dp else if (floating) 6.dp else 4.dp)) {
            if (renaming) {
                InlineName(name, Pc.PanelTitle, size, Modifier.fillMaxWidth(), fontWeight = FontWeight.SemiBold, onDone = onRenamed)
            } else {
                Text(name, color = Pc.PanelTitle, fontSize = size, fontWeight = FontWeight.SemiBold, maxLines = 1, modifier = Modifier.clickable(onClick = onTap))
            }
        }
        menu()
    }
}
