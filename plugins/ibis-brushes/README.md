# ibisPaint brushes

A plugin for ProCraft and ToonCraft (one file, a version 2 plugin naming both in its manifest's
`apps`) that is a brush engine behind the `brush_engine` door (see the guide's "Brush engines of
its own"). Brushes are shared as pictures of QR codes; this plugin reads those pictures, draws the
brushes the way the app that made them draws them, has a brush studio of its own, and can save a
brush as a QR code picture again. It comes with the app, off.

## Trying it out

1. Turn it on: Actions › Plugins in ProCraft, Settings › Plugins in ToonCraft.
2. Get a brush's QR code as a picture (PNG, JPEG, WebP, GIF or BMP). A screenshot or a photo works
   if the code is sharp and whole; several codes in one picture all come in.
3. In the brush library, tap **+**, import, and pick the picture. Each code becomes a brush, named
   as its code names it ("Untitled Brush" when it keeps its base brush's name).
4. Draw. To change a brush, open it in the brush studio: the plugin's own studio opens in place of
   the app's.
5. If something looks wrong, tell us: the picture you imported, what you drew, and a screenshot of
   the same stroke in the app the brush came from if you have one.

With the plugin off, ProCraft still reads the codes itself, on its own round brush: thickness,
opacity, spacing, pressure and its curves, tapered ends, jitter and colour jitter, and speed on
thickness. It says once per import when a brush uses something only the plugin draws (Watercolor,
Double, timed ends, opacity by speed, blur, particles, blend modes, pictures). ToonCraft reads the
codes only through the plugin.

A picture in which no code can be read says so ("No brush QR codes could be read in this picture").
One whose codes hold something else (a link, a colour palette) says they aren't brush QR codes, and a
code whose three corner marks show but that can't be read (blurred, cut off or drawn over) is
counted and said, after any brushes that came in, with a word to try a sharper, larger picture of it.
Codes close together are each read on their own too, and a small code in a large photo at more of
the photo's own size.

## What it draws

- **Timed ends.** A stroke's start and end thin and fade over a time (Start and End Duration), not
  a length: at 100 %, the start reaches 90 % of its width in about 68 ms and the end in about 34 ms,
  at any speed; past 100 % they last longer (up to half a second at 500 %). Width eases in and out,
  opacity and blur change evenly over the same time. Above 100 % the ends swell (200 % is twice the
  width).
- **Taps.** A tap has no ends to thin: it lays one dab as thick as the brush, pressed as hard as the
  pen got, whatever its start and end are set to.
- **Thin lines.** A stroke is as wide as its thickness down to a fraction of a pixel, so a pen touching
  lightly draws a hairline.
- **Square tips.** A code whose pattern is one white pixel means a solid square as wide as the brush,
  upright unless the brush turns it: straight strokes are as thick as the brush, slanted ones up to
  1.41 times, and ends and corners are cut square.
- **Spacing** as a share of each dab's width, counting a dab as at most 30 px across (Max spacing
  for 30 px) and at least 3 px (Spacing for less than 3 px) when those are on; a dab under 48 px
  steps at least 0.45 px with anti-aliasing and MSAA both on. However fast a stroke is flicked, one
  call to the plugin lays at most 2048 dabs (its steps widened to fit, still overlapping), so the app
  never takes it for stuck.
- **Thickness** as the stroke's width: the size slider's px across, as the app that made it measures it.
- **Anti-aliasing off**: whole-pixel sizes, each dab on the pixel grid, hard edges stepped by whole pixels (a blurred brush stays soft) and no line under a pixel thin.
- **Pressure** on thickness, opacity and blur (each taking a share), thickness and opacity through
  their curves when the curves are on: smooth through their points, bending along the circle
  through each point and its neighbours.
- **Speed** on thickness, opacity and blur: above 0 a slow stroke is thinner or fainter and a fast one fuller, below 0 a fast one thinner. Speed is the hand's on the screen, from 500 to 2500 dp a second, smoothed and changing by at most 24000 dp a second each second, the same at any zoom. An app too old to tell plugins the zoom has it read as on a 2048 px canvas fit to a 640 dp wide screen.
- **Jitter**: position (or only across the stroke), thickness, opacity, blur, angle, spacing (each
  dab moved along the path, the step kept), and colour (hue, saturation either way, brightness)
  per dab, per stroke, per endpoint or per particle.
- **Dot**: each dab on a grid of its thickness times the setting.
- **Particles** (scatter): dabs spread within the stroke's width, their size, how many (by the dab's
  area with an absolute size) and whether they crowd its middle or its rim; turned about its middle
  with angle based on centre.
- **Texture moving**: each dab's texture moved with it, away from where it lies fixed to the canvas.
- **Double**: a body in the brush's own colour over an outline in the current colour, the shadow's
  size, angle and distance as the brush says (by whole pixels with anti-aliasing off); the outline goes behind paint already on the layer
  before the stroke (where strokes cross, it doesn't cover an earlier stroke's body), where the app
  lays dabs behind.
- **Watercolor**: it lays the current colour, mixing in the colour it picks up under it (colour
  mix), dilutes what it passes over (wetness) and carries what it picked up (dragging).
- **Blend modes**, eraser and constant opacity.
- **Pictures**: a code names its pattern, texture and blur shape only by a digest of their pixels,
  so the pictures themselves don't come with it. For the pictures the app has built in, the plugin
  carries drawings of its own (drawn by `tools/brush_pictures`), and a brush naming one draws with
  it: so far the tiny paper tiles, the round tips, the rainbow and prism tips, a hard pastel stick
  and a paper grain. Any other (one its maker drew) can't come with the code: the import says which
  brushes lack theirs and what stands in (a plain round tip; no texture or blur shape). Attach it in
  the studio ("Pictures and sharing"); the studio says
  whether the picture is the one the code names. A picture with any clear pixel is read by its
  alpha, else by its red: dark is paint.

## The studio

Seven pages: Basics, Ends, Pressure and speed, Jitter, Particles, Type (Watercolor and Double),
and Pictures and sharing. Each slider and switch writes straight back into the brush's code, so a brush changed
here is still a code. **Save as a QR code picture** writes `<brush name>.png` into a folder you pick
once; it never writes over a file.

## How sure each part is

Measured on the app itself, with brushes exported one setting at a time and strokes captured at
known speeds: every setting's place in the code, the end ramps and their times, swelling, opacity
by speed at four speeds, Double's body and outline, and Watercolor at four settings.

Seen in pictures users drew in the app, not measured with known settings: a tap as thick as the
brush's strokes, and the square tip.

Our own reading, not measured yet: how a blur shape softens the tip, the pressure curves' ends, and
speed at zooms other than the captures' (the hand's on the screen counts the same at each). Not
drawn yet: the texture's size relative to the canvas (Absolute Texture Size off), its lower limit on
the dab's own opacity, and a colour jittered per endpoint fading in along the stroke.

## Where its knowledge comes from

The plugin's code is its own. What it does was learned by exporting brushes from the app with one
control changed at a time and reading which number moved, and by measuring strokes drawn with known
settings. No code, pictures or text of the app's are in it; its pictures are drawn by our own scripts. QR codes are read with `rqrr` and
drawn with `qrcode`, codes packed with `miniz_oxide` and pictures' digests made with `md5`; the PNG
it saves is written here from the format's public specification.
