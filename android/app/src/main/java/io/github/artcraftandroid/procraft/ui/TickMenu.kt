package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** How wide a [TickMenu] is, as the harmony kinds'. */
internal val TickMenuWidth = 195.dp

/**
 * A menu of [names] to pick one from, the one [at] ticked in the words' own colour: the colour models', the harmony
 * kinds' and the plugin store's. [look] says how wide it is and how it looks now ([MenuGrowth]); the rows start [inset] in.
 * As wide as its names take ([fits]), each has room for the tick.
 */
@Composable
internal fun TickMenu(look: Modifier, names: List<String>, at: Int, corner: Dp = 24.dp, inset: Dp = 20.dp, words: TextUnit = 17.sp, fits: Boolean = false, onPick: (Int) -> Unit) {
    Column(look.clip(RoundedCornerShape(corner)).background(Pc.MenuFill).padding(vertical = 9.dp)) {
        names.forEachIndexed { i, name ->
            Row(
                Modifier.fillMaxWidth().height(38.dp).clickable { onPick(i) }.padding(start = inset, end = inset - 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(name, color = Pc.MenuInk, fontSize = words, maxLines = 1, modifier = Modifier.weight(1f))
                if (i == at) Icon(PcIcons.Tick, contentDescription = null, tint = Pc.MenuInk, modifier = Modifier.size(18.dp).testTag("tick")) else if (fits) Spacer(Modifier.width(18.dp))
            }
        }
    }
}
