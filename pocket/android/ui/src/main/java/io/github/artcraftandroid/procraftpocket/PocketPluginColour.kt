package io.github.artcraftandroid.procraftpocket

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.ColourWheelSide
import io.github.artcraftandroid.procraft.core.PluginColour
import io.github.artcraftandroid.procraft.core.PluginControl
import io.github.artcraftandroid.procraft.core.PluginInfo
import io.github.artcraftandroid.procraft.core.PluginSlider
import io.github.artcraftandroid.procraft.core.colourWheelPlace
import io.github.artcraftandroid.procraft.core.pluginColourRgb
import io.github.artcraftandroid.procraft.ui.rgbToHsv

/** The plugin colour [key] a wheel is open for: its [swatch] in the window (pixels) and the colour as it was then. */
data class PluginColourAsked(val key: String, val swatch: Rect, val before: PluginColour)

/** The plugins' colour control [key], as it is now; none if no plugin has it. */
fun pluginColour(list: List<PluginInfo>, key: String): PluginColour? =
    allPluginControls(list).filterIsInstance<PluginControl.Colour>().firstOrNull { it.control.key == key }?.control

/** The plugins [list] with colour [key]'s sliders as [set] has them; none if no plugin's card shows that colour itself. */
fun withColour(list: List<PluginInfo>, key: String, set: List<PluginControl>): List<PluginInfo>? {
    val sliders = set.filterIsInstance<PluginControl.Slider>().associate { it.control.key to it.control }
    val now = { slider: PluginSlider -> sliders[slider.key] ?: slider }
    return changedIn(list, { it is PluginControl.Colour && it.control.key == key }) { c ->
        if (c is PluginControl.Colour) PluginControl.Colour(c.control.copy(hue = now(c.control.hue), saturation = now(c.control.saturation), brightness = now(c.control.brightness))) else c
    }
}

/** A plugin's colour on its card: its label and a round swatch of it; a tap opens the colour wheel by the swatch. */
@Composable
internal fun PluginColourRow(vm: PocketViewModel, colour: PluginColour) {
    val c = LocalPocketColors.current
    var swatch by remember { mutableStateOf(Rect.Zero) }
    val rgb = pluginColourRgb(colour).toInt()
    GroupRow(colour.label, onClick = { vm.colourFor = PluginColourAsked(colour.key, swatch, colour) }) {
        Box(
            Modifier.size(28.dp).onGloballyPositioned { at ->
                swatch = Rect(at.positionInWindow(), androidx.compose.ui.geometry.Size(at.size.width.toFloat(), at.size.height.toFloat()))
            }.clip(CircleShape).background(rgbColour(rgb)).border(1.dp, swatchEdge(c.light), CircleShape),
        )
    }
}

/** The hairline round a swatch, so one of its card's own colour still shows. */
private fun swatchEdge(light: Boolean) = if (light) Color(0xFFC0C0C0) else Color(0xFF5A5A5A)

/** The colour wheel for the plugin colour [asked], by its swatch; each step shows on the interface as it goes. A tap beside it closes it, and it goes with the control. */
@Composable
fun PluginColourWheel(vm: PocketViewModel, asked: PluginColourAsked) {
    val colour = pluginColour(vm.plugins.list, asked.key)
    LaunchedEffect(colour == null) { if (colour == null) vm.colourFor = null }
    InnerBack(true, vm) { vm.colourFor = null }
    if (colour == null) return
    PluginColourPopover(vm, colour, asked, { h, s, v -> vm.plugins.setColour(colour.key, h, s, v) }) { vm.colourFor = null }
}

/** [PluginColourWheel]'s popover, over all of the screen it is given: [colour] now beside the one it had, each step told to [onSet] as hue, saturation and brightness (0 to 1). */
@Composable
internal fun PluginColourPopover(vm: PocketViewModel, colour: PluginColour, asked: PluginColourAsked, onSet: (Float, Float, Float) -> Unit, onClose: () -> Unit) {
    var origin by remember { mutableStateOf(Offset.Zero) }
    BoxWithConstraints(Modifier.fillMaxSize().onGloballyPositioned { origin = it.positionInWindow() }) {
        val density = LocalDensity.current.density
        val s = AdjustSize
        // taller by the brightness slider under the disc, but no taller than the screen: the pickers get the room there is
        val height = (s.PopHeight + BrightnessUnderDisc).coerceAtMost((maxHeight - 16.dp).coerceAtLeast(120.dp))
        val whole = height + s.ArrowHeight
        val top = (asked.swatch.top - origin.y) / density
        val bottom = (asked.swatch.bottom - origin.y) / density
        val place = colourWheelPlace((asked.swatch.center.x - origin.x) / density, top, bottom, s.PopWidth.value, whole.value, maxWidth.value, maxHeight.value)
        val at: Dp = when (place.side) {
            ColourWheelSide.ABOVE -> top.dp - whole
            ColourWheelSide.BELOW -> bottom.dp + s.ArrowHeight
            ColourWheelSide.OVER -> place.top.dp
        }
        val rgb = pluginColourRgb(colour).toInt()
        val pickRgb = { to: Int ->
            val hsv = rgbToHsv(to)
            // a grey keeps the hue it had
            onSet(if (hsv[1] > 0f) hsv[0] else colour.hue.value / 360f, hsv[1], hsv[2])
        }
        ColoursPopover(
            place.left.dp, at, height, popArrowX(place.tip.dp), place.side, onClose,
            atTitle = { BeforeAndNow(pluginColourRgb(asked.before).toInt(), rgb) { onSet(asked.before.hue.value / 360f, asked.before.saturation.value, asked.before.brightness.value) } },
        ) { tab, modifier ->
            HsbColourPickers(vm, rgb, colour.hue.value / 360f, colour.saturation.value, colour.brightness.value, tab, modifier, onSet, pickRgb, brightnessSlider = true)
        }
    }
}

/** The colour [before] (a tap goes back to it) beside the one [now]. */
@Composable
private fun BeforeAndNow(before: Int, now: Int, onBack: () -> Unit) {
    val shape = SmoothCornerShape(6.dp)
    Row(Modifier.size(43.dp, 25.dp).clip(shape).border(1.dp, swatchEdge(LocalPocketColors.current.light), shape)) {
        Box(Modifier.weight(1f).fillMaxHeight().background(rgbColour(before)).clickable(onClick = onBack))
        Box(Modifier.weight(1f).fillMaxHeight().background(rgbColour(now)))
    }
}
