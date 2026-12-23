//! What works on the artwork with a mode open over it (a transform, an adjustment, Liquify,
//! Recolor, text being edited, a selection's freehand shapes, an animation playing) keeps what the
//! mode made first: the picture and the undo steps come out as with the mode ended by hand before it
//! (on a headless GPU; skipped without one).

use std::sync::Arc;

use crate::tests::{sample, session, text_info};
use crate::{Adjustment, CanvasSession, KeyShortcut, PointerKind};

/// The modes that lie over the artwork.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Over {
    Transform,
    Hue,
    Liquify,
    Recolor,
    Text,
    Playing,
}

const OVER: [Over; 6] = [Over::Transform, Over::Hue, Over::Liquify, Over::Recolor, Over::Text, Over::Playing];

fn dot(s: &CanvasSession, x: f32, y: f32) {
    s.stroke_begin(PointerKind::Finger, vec![sample(x, y, 0.0)]);
    s.stroke_end(vec![]);
}

/// Two layers painted, the upper current.
fn drawn() -> Option<Arc<CanvasSession>> {
    let s = session(100, 100)?;
    s.set_brush_size(0.5);
    s.set_color(0.8, 0.1, 0.1);
    dot(&s, 30.0, 30.0);
    s.add_layer();
    s.set_color(0.1, 0.2, 0.9);
    dot(&s, 40.0, 40.0);
    Some(s)
}

/// Opens the mode and changes something in it.
fn open(s: &CanvasSession, over: Over) {
    match over {
        Over::Transform => {
            assert!(s.transform_begin().is_some());
            for _ in 0..12 {
                s.key_nudged();
            }
        }
        Over::Hue => {
            assert!(s.adjustment_start(Adjustment::Hsb));
            s.adjustment_hsb(0.8, 0.5, 0.5);
        }
        Over::Liquify => {
            assert!(s.adjustment_start(Adjustment::Liquify));
            s.adjustment_liquify_stroke(vec![40.0, 40.0, 1.0, 0.0], true, true);
            s.adjustment_liquify_stroke(vec![70.0, 60.0, 1.0, 16.0], false, true);
            s.adjustment_liquify_lift();
        }
        Over::Recolor => {
            s.recolor_start(40.0, 40.0, 0.1, 0.9, 0.1, 0.5);
        }
        Over::Text => {
            assert!(s.text_begin(None, text_info("Hi")).is_some());
            // (drawn as the apps draw it: another test may have given the fonts, which all share)
            s.draw_text_into_layer();
        }
        Over::Playing => {
            s.set_animation_assist(true);
            s.set_play_frame(Some(0));
        }
    }
}

/// Ends it, keeping what it made (nothing once it is over).
fn end(s: &CanvasSession, over: Over) {
    match over {
        Over::Transform => _ = s.transform_end(true),
        Over::Hue | Over::Liquify => _ = s.adjustment_end(true),
        Over::Recolor => s.recolor_end(),
        Over::Text => s.text_end(true),
        Over::Playing => s.set_play_frame(None),
    }
}

impl CanvasSession {
    fn key_nudged(&self) {
        self.transform_arrow(1.0, 1.0);
    }

    fn at_hand(&self) -> u64 {
        self.layers().iter().find(|l| l.current).map_or(0, |l| l.id)
    }
}

/// The picture, the layers as the panel lists them, and what the document holds.
fn seen(s: &CanvasSession) -> (Vec<u8>, String) {
    let layers: Vec<String> =
        s.layers().iter().map(|l| format!("{} {} {} {}", l.name, l.visible, l.current, l.opacity)).collect();
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    canvas.render_finished(gpu, &mut st.doc);
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    (canvas.read_composite(gpu).unwrap(), layers.join(", "))
}

/// How two pictures differ, if by more than rounding.
fn differ(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > 3).count()
}

type Work = (&'static str, fn(&CanvasSession));

/// What the keys, the QuickMenu, the gestures and the plugins' commands do to the artwork.
const WORK: [Work; 22] = [
    ("clear", |s| s.clear_layer()),
    ("cut", |s| _ = s.cut_layer()),
    ("copy and paste", |s| {
        if let Some(c) = s.copy_layer() {
            s.paste(c);
        }
    }),
    ("copy the canvas and paste", |s| {
        if let Some(c) = s.copy_canvas() {
            s.paste(c);
        }
    }),
    ("new layer", |s| _ = s.add_layer()),
    ("duplicate", |s| _ = s.duplicate_layer(s.at_hand())),
    ("delete", |s| _ = s.delete_layer(s.at_hand())),
    ("merge down", |s| _ = s.merge_down(s.at_hand())),
    ("fill", |s| _ = s.fill_layer(s.at_hand())),
    ("invert", |s| _ = s.invert_layer(s.at_hand())),
    ("select contents", |s| _ = s.select_layer_contents(s.at_hand())),
    ("alpha lock", |s| _ = s.set_layer_alpha_lock(s.at_hand(), true)),
    ("reference", |s| _ = s.set_layer_reference(s.at_hand(), true)),
    ("hide", |s| _ = s.set_layer_visible(s.at_hand(), false)),
    ("solo", |s| _ = s.hold_visibility(s.at_hand())),
    ("flip", |s| s.flip_canvas(true)),
    ("another layer", |s| {
        let id = s.layers().last().map_or(0, |l| l.id);
        s.select_layer(id);
    }),
    ("guide", |s| _ = s.set_guide_on(true)),
    ("assist", |s| _ = s.toggle_layer_assist()),
    ("adjust", |s| {
        if s.adjustment_start(Adjustment::ColorBalance) {
            s.adjustment_end(false);
        }
    }),
    ("transform", |s| {
        if s.transform_begin().is_some() {
            s.transform_end(false);
        }
    }),
    ("size", |s| {
        s.set_brush_size(0.7);
        s.set_tool(crate::ToolKind::Erase);
        s.key_view(KeyShortcut::ZoomView { by: 1.1 });
    }),
];

#[test]
fn work_under_an_open_mode_keeps_what_the_mode_made() {
    let mut wrong = Vec::new();
    for over in OVER {
        for (what, work) in WORK {
            // the guide shown under a transform or an adjustment lets it go on, and is no step (nothing
            // of theirs is lost); the canvas copied as an animation plays is the frame showing
            let goes_on = matches!(over, Over::Transform | Over::Hue | Over::Liquify) && what == "guide";
            if goes_on || (over == Over::Playing && what == "copy the canvas and paste") {
                continue;
            }
            let run = |ended_first: bool| {
                let s = drawn()?;
                open(&s, over);
                if ended_first {
                    end(&s, over);
                }
                work(&s);
                if !ended_first {
                    end(&s, over);
                }
                let mut states = vec![(String::new(), seen(&s))];
                while let Some(name) = s.undo() {
                    states.push((name, seen(&s)));
                    if states.len() > 20 {
                        break;
                    }
                }
                Some(states)
            };
            let (Some(open_under), Some(ended)) = (run(false), run(true)) else { return };
            let names = |v: &[(String, (Vec<u8>, String))]| v.iter().map(|s| s.0.clone()).collect::<Vec<_>>();
            if names(&open_under) != names(&ended) {
                wrong.push(format!("{over:?}, {what}: steps {:?}, not {:?}", names(&open_under), names(&ended)));
            }
            for (i, (a, b)) in open_under.iter().zip(&ended).enumerate() {
                let n = differ(&a.1.0, &b.1.0);
                if n > 0 || a.1.1 != b.1.1 {
                    wrong.push(format!("{over:?}, {what}: {i} undone: {n} bytes; {} / {}", a.1.1, b.1.1));
                    break;
                }
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}
