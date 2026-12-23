//! The pop-up palette's ring in the desktop's own window, from the plugin the app comes with: opened
//! where the pen is, a colour tapped on it with the pointer. Drawn on a headless GPU as the window
//! draws it; no window opens. `PROCRAFT_DUMP=dir` writes a picture of it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use procraft_core::{PanelRow, Plugins};

use super::reference_tests::Shot;

const PALETTE: &str = "io.github.artcraftandroid.pop-up-palette";

#[test]
fn the_pop_up_palette_opens_where_the_pen_is_and_goes_once_a_colour_is_taken() {
    let dir = std::env::temp_dir().join(format!("procraft-palette-shots-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let plugins = Plugins::with_bundled(dir.to_string_lossy().into_owned());
    let Some(mut shot) = Shot::open(Arc::clone(&plugins), (900, 700)) else { return };
    shot.session.set_color(0.0, 1.0, 0.0);
    assert!(plugins.set_on(PALETTE.into(), true));
    // the pen's button pressed: the window goes on drawing, and the ring is there soon after
    let pressed = Instant::now();
    assert!(plugins.run_action_at(format!("{PALETTE}.open"), Arc::clone(&shot.session), 700.0, 500.0));
    shot.until("the ring", |s| s.ui.prefs.plugins.panel().is_some());
    println!("the ring was there {:?} after the press, its start and eight frames in it", pressed.elapsed());
    let panel = plugins.panel().unwrap();
    assert!(panel.ring);
    assert_eq!(panel.at.map(|at| (at.x, at.y)), Some((700.0, 500.0)));
    let PanelRow::Colours { colours, chosen, .. } = &panel.rows[0] else { panic!("{:?}", panel.rows) };
    assert_eq!((colours.first(), *chosen), (Some(&0x00_FF00), Some(0)));
    // its colour drawn round where the pen is, and gone with the ring
    let green = |shot: &Shot| {
        let picture = shot.picture();
        let near = |x: u32, y: u32| (550..850).contains(&x) && (350..650).contains(&y);
        picture.enumerate_pixels().filter(|(x, y, p)| near(*x, *y) && p.0[..3] == [0, 255, 0]).count()
    };
    let shown = green(&shot);
    assert!(shown > 100, "{shown} pixels of its colour");
    shot.keep("palette.png");
    assert!(plugins.panel_touched(0, 0.0, Arc::clone(&shot.session)));
    shot.until("the ring gone", |s| s.ui.prefs.plugins.panel().is_none());
    assert_eq!(green(&shot), 0);
    assert!(pressed.elapsed() < Duration::from_secs(30));
    drop(shot);
    let _ = std::fs::remove_dir_all(&dir);
}
