//! Krita's sets of reference pictures (`.krf`): a zip with `reference_images.xml`, which lists them
//! bottom first, and each picture as a PNG (`reference_images/0.png` and on). What an entry says:
//! the picture's file (or `file://` and a path, for one only linked to), its width and height and the
//! map that places it, in points (72 to the inch, from the canvas's top left), its opacity and
//! saturation, whether it keeps its aspect ratio, and what shows of it, as shares of it.

use crate::svg::{self, Matrix};
use crate::xml::{self, Element, Node};

/// The list's place in the zip, and what the zip says it is.
pub const LIST: &str = "reference_images.xml";
pub const MIMETYPE: &str = "application/x-krita-reference-images";

/// Picture `i`'s place in the zip.
pub fn picture_name(i: usize) -> String {
    format!("reference_images/{i}.png")
}

/// One of a set's pictures, its place in points.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Its file in the zip; none for one only linked to.
    pub file: Option<String>,
    pub size: [f32; 2],
    pub transform: Matrix,
    pub opacity: f32,
    pub saturation: f32,
    pub crop: [f32; 4],
    pub keep_shape: bool,
}

/// The pictures the list `text` names, bottom first; none if it isn't such a list.
pub fn read(text: &str) -> Option<Vec<Entry>> {
    let root = xml::parse(text)?;
    if root.name != "referenceimages" {
        return None;
    }
    let listed = root.elements().filter(|e| e.name == "referenceimage");
    Some(listed.filter_map(entry).collect())
}

fn entry(e: &Element) -> Option<Entry> {
    let n = |name: &str, or: f32| e.number(name).unwrap_or(or);
    let size = [n("width", 100.0), n("height", 100.0)];
    let src = e.attribute("src")?;
    (size[0] > 0.0 && size[1] > 0.0).then(|| Entry {
        file: (!src.starts_with("file://") && !src.is_empty()).then(|| src.to_owned()),
        size,
        transform: svg::transform(e.attribute("transform").unwrap_or_default()),
        opacity: n("opacity", 1.0),
        saturation: n("saturation", 1.0),
        crop: [n("cropLeft", 0.0), n("cropTop", 0.0), n("cropWidth", 1.0), n("cropHeight", 1.0)],
        keep_shape: e.attribute("keepAspectRatio").is_none_or(|v| v.eq_ignore_ascii_case("true")),
    })
}

/// The list naming `entries`, bottom first.
pub fn write(entries: &[Entry]) -> String {
    let mut root = Element { name: "referenceimages".to_owned(), ..Element::default() };
    for (i, e) in entries.iter().enumerate() {
        let mut one = Element { name: "referenceimage".to_owned(), ..Element::default() };
        let m = e.transform.map(|v| v.to_string()).join(" ");
        let attributes = [
            ("src", e.file.clone().unwrap_or_else(|| picture_name(i))),
            ("width", e.size[0].to_string()),
            ("height", e.size[1].to_string()),
            ("keepAspectRatio", e.keep_shape.to_string()),
            ("transform", format!("matrix({m})")),
            ("opacity", e.opacity.to_string()),
            ("saturation", e.saturation.to_string()),
            ("cropLeft", e.crop[0].to_string()),
            ("cropTop", e.crop[1].to_string()),
            ("cropWidth", e.crop[2].to_string()),
            ("cropHeight", e.crop[3].to_string()),
        ];
        for (name, value) in attributes {
            one.set_attribute(name, &value);
        }
        root.children.push(Node::Element(one));
    }
    // i18n: literal
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{}", root.to_xml())
}

impl Entry {
    /// The map from the picture's own pixels (`pixels` big) to the pixels of a canvas of `dpi`.
    pub fn place(&self, pixels: [f32; 2], dpi: f32) -> Matrix {
        let k = dpi / 72.0;
        let m = self.transform;
        let (sx, sy) = (self.size[0] / pixels[0].max(1.0), self.size[1] / pixels[1].max(1.0));
        [m[0] * sx * k, m[1] * sx * k, m[2] * sy * k, m[3] * sy * k, m[4] * k, m[5] * k]
    }

    /// A picture `pixels` big placed by `place` on a canvas of `dpi`, as a set keeps it: as many
    /// points as it has pixels there, its map the rest.
    pub fn placed(pixels: [f32; 2], place: Matrix, dpi: f32) -> Entry {
        let k = dpi / 72.0;
        let [a, b, c, d, e, f] = place;
        Entry {
            file: None,
            size: pixels.map(|v| v / k),
            transform: [a, b, c, d, e / k, f / k],
            opacity: 1.0,
            saturation: 1.0,
            crop: [0.0, 0.0, 1.0, 1.0],
            keep_shape: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Matrix, b: Matrix) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3)
    }

    #[test]
    fn a_list_krita_wrote_is_read() {
        // as Krita 5 writes one: a picture moved, one turned and cropped, one only linked to
        let text = r#"<referenceimages>
            <referenceimage src="reference_images/0.png" width="180" height="90" keepAspectRatio="true"
                transform="translate(-200, 14.4)" opacity="1" saturation="1"
                cropLeft="0" cropTop="0" cropWidth="1" cropHeight="1"/>
            <referenceimage src="reference_images/1.png" width="72" height="72" keepAspectRatio="false"
                transform="matrix(0 2 -2 0 30 40)" opacity="0.5" saturation="0.25"
                cropLeft="0.1" cropTop="0.2" cropWidth="0.5" cropHeight="0.6"/>
            <referenceimage src="file:///home/jane/cat.jpg" width="10" height="10" transform=""/>
        </referenceimages>"#;
        let set = read(text).unwrap();
        assert_eq!(set.len(), 3);
        // at 300 dpi a point is 300/72 pixels: 180 points of a picture 750 pixels wide
        assert!(near(set[0].place([750.0, 375.0], 300.0), [1.0, 0.0, 0.0, 1.0, -833.3333, 60.0]), "{set:?}");
        // at 72 as many as the points say
        assert!(near(set[1].place([144.0, 144.0], 72.0), [0.0, 1.0, -1.0, 0.0, 30.0, 40.0]));
        assert_eq!((set[1].opacity, set[1].saturation, set[1].keep_shape), (0.5, 0.25, false));
        assert_eq!(set[1].crop, [0.1, 0.2, 0.5, 0.6]);
        assert_eq!((set[2].file.as_deref(), set[2].keep_shape), (None, true));
        assert!(read("<other/>").is_none() && read("nothing").is_none());
    }

    #[test]
    fn a_set_written_is_read_as_it_was() {
        let place = [0.5, 0.25, -0.25, 0.5, -1234.5, 678.25];
        let mut one = Entry::placed([1600.0, 900.0], place, 300.0);
        (one.opacity, one.saturation, one.crop, one.keep_shape) = (0.4, 0.0, [0.25, 0.0, 0.5, 1.0], false);
        let two = Entry::placed([20.0, 10.0], [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 300.0);
        let set = read(&write(&[one.clone(), two.clone()])).unwrap();
        assert_eq!(set[0], Entry { file: Some(picture_name(0)), ..one });
        assert_eq!(set[1], Entry { file: Some(picture_name(1)), ..two });
        assert!(near(set[0].place([1600.0, 900.0], 300.0), place), "{:?}", set[0]);
        // brought into an artwork of another resolution it keeps its size in print
        assert!(near(set[0].place([1600.0, 900.0], 150.0), place.map(|v| v / 2.0)));
    }
}
