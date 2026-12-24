package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.PopupPositionProvider
import androidx.compose.ui.window.PopupProperties
import io.github.artcraftandroid.procraft.canvas.CanvasViewModel
import io.github.artcraftandroid.procraft.core.ColourWheelSide
import io.github.artcraftandroid.procraft.core.PluginColour
import io.github.artcraftandroid.procraft.core.colourWheelPlace
import io.github.artcraftandroid.procraft.core.pluginColourRgb
import io.github.artcraftandroid.procraft.core.pluginColourWithin
import kotlin.math.roundToInt

/** The compact picker's tallest page (its values), for the side of the swatch it opens on. */
private const val TALLEST_PICKER = 396f

/** The plugin colour [colour] as the pickers show and change one: no further than its sliders go, each change told to [onSet] as hue, saturation and brightness (0 to 1). */
class PluginColourPick(private val colour: PluginColour, private val onSet: (Float, Float, Float) -> Unit) : ColorPick {
    // as its sliders have it, so a grey or black keeps its hue
    override var hue by mutableFloatStateOf(colour.hue.value / 360f)
        private set
    override var saturation by mutableFloatStateOf(colour.saturation.value)
        private set
    override var brightness by mutableFloatStateOf(colour.brightness.value)
        private set

    private val first = pluginColourRgb(colour).toInt()

    override fun rgb() = hsvToRgb(hue, saturation, brightness)

    override fun setHsv(h: Float, s: Float, v: Float) {
        val (hue, saturation, brightness) = pluginColourWithin(colour, h, s, v)
        this.hue = hue
        this.saturation = saturation
        this.brightness = brightness
        onSet(hue, saturation, brightness)
    }

    override fun setRgb(rgb: Int) {
        // back to the colour it had: exactly as its sliders were
        if (rgb == first) return setHsv(colour.hue.value / 360f, colour.saturation.value, colour.brightness.value)
        val hsv = rgbToHsv(rgb)
        setHsv(if (hsv[1] > 0f) hsv[0] else hue, hsv[1], hsv[2])
    }
}

/** A plugin's colour on its card: its label and a round swatch of it; a tap opens the app's colour wheel by the swatch, and a drag there shows on the interface as it goes. */
@Composable
internal fun PluginColourRow(colour: PluginColour, vm: CanvasViewModel) {
    var open by remember(colour.key) { mutableStateOf(false) }
    // the swatch in the window, pixels
    var swatch by remember { mutableStateOf(Rect.Zero) }
    val rgb = pluginColourRgb(colour).toInt()
    val said = colourName(rgb)
    Row(
        Modifier.fillMaxWidth().height(44.dp).clickable { open = true }.padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(colour.label, color = Pc.ActionsRow, fontSize = 17.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f).padding(end = 12.dp))
        Box(
            Modifier.size(28.dp).onGloballyPositioned { at ->
                val from = at.positionInWindow()
                swatch = Rect(from.x, from.y, from.x + at.size.width, from.y + at.size.height)
            }.semantics { contentDescription = said }.clip(CircleShape).background(Color(0xFF000000 or rgb.toLong())).border(1.dp, Pc.SwatchEdge, CircleShape),
        )
    }
    if (open) PluginColourWheel(colour, vm, swatch) { open = false }
}

/** The app's colour wheel for a plugin's [colour], by its [swatch] (in the window, pixels), until a touch beside it. */
@Composable
private fun PluginColourWheel(colour: PluginColour, vm: CanvasViewModel, swatch: Rect, onClose: () -> Unit) {
    val set by rememberUpdatedState { h: Float, s: Float, b: Float -> vm.setPluginColour(colour.key, h, s, b) }
    val before = remember(colour.key) { pluginColourRgb(colour).toInt() }
    val pick = remember(colour.key) { PluginColourPick(colour) { h, s, b -> set(h, s, b) } }
    // the popup's own points, which the row's aren't in a panel made larger or smaller
    val density = popupDensity(1f)
    val window = LocalWindowInfo.current.containerSize
    fun points(pixels: Float) = pixels / density.density
    val place = colourWheelPlace(
        points(swatch.center.x), points(swatch.top), points(swatch.bottom),
        CompactColorsWidth.value, TALLEST_PICKER, points(window.width.toFloat()), points(window.height.toFloat()),
    )
    // room round it for its shadow to fade out in
    val room = with(density) { PopupShadowRoom.toPx() }
    val left = place.left * density.density - room
    PcPopup(
        popupPositionProvider = object : PopupPositionProvider {
            override fun calculatePosition(anchorBounds: IntRect, windowSize: IntSize, layoutDirection: LayoutDirection, popupContentSize: IntSize): IntOffset {
                val top = when (place.side) {
                    ColourWheelSide.ABOVE -> swatch.top + room - popupContentSize.height
                    ColourWheelSide.BELOW -> swatch.bottom - room
                    ColourWheelSide.OVER -> place.top * density.density - room
                }
                return IntOffset(left.roundToInt(), top.roundToInt())
            }
        },
        onDismissRequest = onClose,
        properties = PopupProperties(focusable = true, clippingEnabled = false),
    ) {
        // never taller than the window: on a short one the picker scrolls, its tabs staying
        val most = (points(window.height.toFloat()) - 16f).coerceAtLeast(120f).dp
        val side = when (place.side) {
            ColourWheelSide.ABOVE -> ArrowSide.BOTTOM
            ColourWheelSide.BELOW -> ArrowSide.TOP
            ColourWheelSide.OVER -> ArrowSide.NONE
        }
        CompactColors(vm, pick, arrowX = place.tip.dp, modifier = Modifier.padding(PopupShadowRoom).heightIn(max = most), side = side, before = before, brightnessSlider = true)
    }
}
