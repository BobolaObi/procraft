package io.github.artcraftandroid.procraftpocket

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** The panels as measured: what they list, in order, and how tall they stand. */
class PocketPanelsTest {
    @Test
    fun theColourPanelStandsAsTallAsItsTab() {
        // its grabber per tab, on an 844-pt screen
        assertEquals(listOf(311f, 292f, 307f, 324f, 392f), ColourTab.entries.map { 844f - it.sheetHeight.value })
        assertEquals(68f, PocketSize.ColourTab.value, 0.01f)
        assertEquals(67f, PocketSize.ColourTabPitch.value, 0.01f)
    }

    @Test
    fun theBrushStudioHasThePhonesThirteenPages() {
        assertEquals(
            listOf("Stroke path", "Stabilization", "Taper", "Shape", "Grain", "Rendering", "Wet Mix", "Color dynamics", "Dynamics", "Pressure", "Properties", "Preview", "About this brush"),
            POCKET_STUDIO.map { it.name },
        )
        assertTrue("every key once", POCKET_STUDIO_KEYS.size == POCKET_STUDIO_KEYS.toSet().size)
        assertEquals(listOf("Spacing", "Spacing Jitter", "Jitter Lateral", "Jitter Linear", "Fall off"),
            POCKET_STUDIO[0].sections[0].rows.map { (it as StudioRow.Slider).label })
    }

    @Test
    fun studioValuesReadAsThePhoneShowsThem() {
        // one brush's readings: Rotation Follow stroke, Count 2, Scatter 3%, Maximum size 306%, Movement 95%, Count jitter None
        assertEquals("Follow stroke", studioText(1f, Shown.Follow))
        assertEquals("2", studioText(1f / 15f, Shown.Count))
        assertEquals("3%", studioText(0.03f, Shown.Percent))
        assertEquals("306%", studioText(0.4718f, Shown.Size))
        assertEquals("95%", studioText(0.95f, Shown.Movement))
        assertEquals("None", studioText(0f, Shown.Percent))
        assertEquals("Max", studioText(1f, Shown.Percent))
        // the ends that read by name
        assertEquals("Sharp", studioText(0f, Shown.Tip))
        assertEquals("Follow size", studioText(0f, Shown.Zoom))
        assertEquals("Disabled", studioText(0f, Shown.Charge))
        // a value just short of an end never rounds onto it
        assertEquals("99%", studioText(0.998f, Shown.Percent))
        assertEquals("1%", studioText(0.002f, Shown.Percent))
        val kinds = POCKET_STUDIO.flatMap { p -> p.sections.flatMap { it.rows } }.filterIsInstance<StudioRow.Slider>().associate { it.key to it.shown }
        assertEquals(Shown.Follow, kinds["shape_rotation"])
        assertEquals(Shown.Count, kinds["count"])
        assertEquals(Shown.Size, kinds["max_size"])
    }

    @Test
    fun delaysAndTimersReadAndSitAsMeasured() {
        val d = PocketDelays()
        assertEquals(listOf("0.65s", "0.40s", "0.65s", "0.66s", "25.0%"), DelayRow.entries.map { delayText(it, d[it]) })
        assertEquals(listOf("Rapid Undo Delay", "Eyedropper Delay", "QuickShape Delay", "Auto-hide Interface", "Selection mask visibility"), DelayRow.entries.map { it.label })
        // the thumbs' centres on a 46.7-343.3 travel: 162.3, 108.2, 162.3, 60.3, 93.7
        val measured = listOf(162.3f, 108.2f, 162.3f, 60.3f, 93.7f)
        DelayRow.entries.forEachIndexed { i, row ->
            assertEquals(row.label, measured[i], 46.7f + delaySlider(row, d[row]) * (343.3f - 46.7f), 4f)
        }
        // a slider's ends are its range's, and a value is kept within it
        assertEquals(0.1f, delayAt(DelayRow.RapidUndo, 0f), 1e-4f)
        assertEquals(1.5f, delayAt(DelayRow.Eyedropper, 1f), 1e-4f)
        assertEquals(1.5f, d.with(DelayRow.QuickShape, 9f).quickShape, 1e-4f)
        assertEquals(0.66f, d.with(DelayRow.AutoHide, Float.NaN).autoHide, 1e-4f)
        // the touches take the delays in milliseconds; a held finger picks, three fingers down open Copy & Paste
        val t = pocketTouchSettings(d.with(DelayRow.Eyedropper, 0.5f))
        assertEquals(500.0, t.holdMs, 1e-3)
        assertEquals(650.0, t.rapidUndoMs, 1e-3)
        assertEquals(io.github.artcraftandroid.procraft.core.GestureAction.EYEDROPPER, t.hold)
        assertEquals(io.github.artcraftandroid.procraft.core.GestureAction.COPY_PASTE, t.threeSwipe)
        assertTrue(t.fingerPaint)
    }

    @Test
    fun harmonySetsItsColoursRoundTheWheel() {
        assertEquals(listOf("Complementary", "Split Complementary", "Analogous", "Triadic", "Tetradic"), HarmonyMode.entries.map { it.label })
        val near = { want: List<Float>, got: List<Float> -> want.zip(got).forEach { (w, g) -> assertEquals(w, g, 1e-4f) }; assertEquals(want.size, got.size) }
        near(listOf(0.1f, 0.6f), harmonyHues(0.1f, HarmonyMode.Complementary))
        near(listOf(0.05f, 0.05f + 30f / 360f, 0.05f - 30f / 360f + 1f), harmonyHues(0.05f, HarmonyMode.Analogous))
        near(listOf(0.9f, 0.9f + 1f / 3f - 1f, 0.9f + 2f / 3f - 1f), harmonyHues(0.9f, HarmonyMode.Triadic))
        assertEquals(4, harmonyHues(0.5f, HarmonyMode.Tetradic).size)
        assertTrue(harmonyHues(0.99f, HarmonyMode.SplitComplementary).all { it in 0f..1f })
    }

    @Test
    fun panelsListWhatThePhoneLists() {
        assertEquals(listOf(4, 3, 6, 2), ADJUSTMENT_GROUPS.map { it.size })
        assertEquals("Hue, Saturation, Brightness", ADJUSTMENT_GROUPS[0][0].second)
        assertEquals(listOf("Add", "Canvas", "Share", "Video", "Prefs", "Help", "Plugins"), ActionsTab.entries.map { it.label })
        assertEquals(listOf("Disc", "Classic", "Harmony", "Value", "Palettes"), ColourTab.entries.map { it.label })
        assertEquals(
            listOf("Rename", "Select", "Copy", "Fill Layer", "Clear", "Alpha Lock", "Mask", "Clipping Mask", "Invert", "Reference", "Merge Down", "Combine Down"),
            LAYER_OPTIONS.map { it.first },
        )
        assertEquals(listOf("Automatic", "Freehand", "Rectangle", "Ellipse"), SELECT_KINDS.map { it.second })
        assertEquals(listOf("Freeform", "Uniform", "Distort", "Warp"), TRANSFORM_KINDS.map { it.second })
        assertEquals("N", blendLetter("Normal"))
    }
}
