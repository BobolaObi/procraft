package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * A row of small buttons on a plugin's panel, for both interfaces: [label], then [buttons] side by side
 * under it, on as many lines as they take, each tapped on its own ([onTap] its place).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun PanelButtonsRow(label: String, buttons: List<String>, ink: Color, fill: Color, accent: Color, onTap: (Int) -> Unit) {
    Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 10.dp, bottom = 12.dp)) {
        Text(label, color = ink, fontSize = 17.sp, maxLines = 1)
        FlowRow(
            Modifier.padding(top = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            buttons.forEachIndexed { at, words ->
                Box(
                    Modifier.heightIn(min = 36.dp).clip(RoundedCornerShape(9.dp)).background(fill).clickable { onTap(at) }.padding(horizontal = 12.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(words, color = accent, fontSize = 15.sp, maxLines = 1)
                }
            }
        }
    }
}
