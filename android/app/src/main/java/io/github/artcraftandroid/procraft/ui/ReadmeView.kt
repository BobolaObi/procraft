package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.ReadmeBlock

/** The https page [url] (a plugin's repository) opened in the system's browser; nothing if none can. */
fun openWebPage(context: android.content.Context, url: String) {
    if (!url.startsWith("https://")) return
    runCatching {
        context.startActivity(
            android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(url)).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}

/**
 * A plugin's README (or its release's notes) as the plugin store's page shows it, in both
 * interfaces: headings, paragraphs, list items, quotes, code and rules, as the core read them
 * from its Markdown. Only words: nothing in it is followed or run. [ink] for its words, [title] for
 * headings, [faint] for quotes' bars and rules, [codeFill] behind code.
 */
@Composable
fun ReadmeView(blocks: List<ReadmeBlock>, ink: Color, title: Color, faint: Color, codeFill: Color, modifier: Modifier = Modifier) {
    Column(modifier.fillMaxWidth()) {
        for (block in blocks) {
            when (block) {
                is ReadmeBlock.Heading -> Text(
                    block.text,
                    color = title,
                    fontSize = when (block.level.toInt()) { 1 -> 22.sp; 2 -> 19.sp; else -> 17.sp },
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.padding(top = 12.dp, bottom = 6.dp),
                )
                is ReadmeBlock.Paragraph -> Text(block.text, color = ink, fontSize = 15.sp, modifier = Modifier.padding(bottom = 8.dp))
                is ReadmeBlock.Item -> Row(Modifier.padding(start = (block.depth.toInt() * 16).dp, bottom = 4.dp)) {
                    Text(block.number?.let { "$it." } ?: "•", color = ink, fontSize = 15.sp, modifier = Modifier.width(24.dp))
                    Text(block.text, color = ink, fontSize = 15.sp)
                }
                is ReadmeBlock.Quote -> Row(Modifier.padding(bottom = 8.dp)) {
                    Box(Modifier.width(3.dp).height(20.dp).background(faint))
                    Text(block.text, color = ink, fontSize = 15.sp, modifier = Modifier.padding(start = 10.dp))
                }
                is ReadmeBlock.Code -> Box(
                    Modifier.fillMaxWidth().padding(bottom = 8.dp).clip(RoundedCornerShape(8.dp)).background(codeFill)
                        .horizontalScroll(rememberScrollState()).padding(10.dp),
                ) {
                    Text(block.text, color = ink, fontSize = 13.sp, fontFamily = FontFamily.Monospace, softWrap = false)
                }
                ReadmeBlock.Rule -> Box(Modifier.fillMaxWidth().padding(vertical = 8.dp).height(1.dp).background(faint))
            }
        }
    }
}
