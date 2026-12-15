//! The iPad app's sliders laid out by hand (`ios/ProCraft`): a `ZStack(alignment: .leading)` whose
//! parts are placed by `.offset(x:)` from its leading edge, framed to the row's width. A stack is
//! only as wide as its widest part, and a frame centres what it holds unless told otherwise: where
//! no part spans the row (a track drawn short of its ends, the blue and grey halves of a slider
//! each shorter than the row), every part moved over by half what the stack lacked. Liquify's four
//! sliders each began their track somewhere else, by how far each was set (Discord, 0.0.9): the
//! frame has to hold the stack to its leading edge.

use std::path::{Path, PathBuf};

/// How many stacks laid out by offsets and framed to a width there are in `swift`, and the lines
/// of those framed without `alignment: .leading`.
fn centred_offset_stacks(swift: &str) -> (usize, Vec<usize>) {
    let lines: Vec<&str> = swift.lines().collect();
    let (mut stacks, mut centred) = (0, Vec::new());
    for (i, line) in lines.iter().enumerate() {
        if !line.contains("ZStack(alignment: .leading) {") {
            continue;
        }
        // its body, to the brace that closes it
        let mut depth = 0i32;
        let mut end = i;
        for (j, l) in lines.iter().enumerate().skip(i) {
            depth += l.matches('{').count() as i32 - l.matches('}').count() as i32;
            end = j;
            if depth <= 0 {
                break;
            }
        }
        let body = &lines[i..=end];
        if !body.iter().any(|l| l.contains(".offset(x:")) {
            continue;
        }
        // what frames it, past any comment
        let Some(frame) = lines.iter().skip(end + 1).map(|l| l.trim()).find(|l| !l.is_empty() && !l.starts_with("//"))
        else {
            continue;
        };
        if !frame.starts_with(".frame(width:") {
            continue;
        }
        stacks += 1;
        if !frame.contains("alignment: .leading") {
            centred.push(i + 1);
        }
    }
    (stacks, centred)
}

fn swift_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            swift_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "swift") {
            out.push(path);
        }
    }
}

#[test]
fn the_ipad_s_sliders_laid_out_by_offsets_start_at_their_row_s_edge() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ios/ProCraft");
    let mut files = Vec::new();
    swift_files(&root, &mut files);
    files.sort();
    assert!(files.len() > 50, "the iPad app's sources: {} files under {}", files.len(), root.display());
    let (mut stacks, mut centred) = (0, Vec::new());
    for file in &files {
        let swift = std::fs::read_to_string(file).unwrap_or_default();
        let (n, lines) = centred_offset_stacks(&swift);
        stacks += n;
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        centred.extend(lines.into_iter().map(|line| format!("{name}:{line}")));
    }
    // (the scan finds them: the panels' sliders, the colour bars, the switches)
    assert!(stacks >= 15, "{stacks} stacks laid out by offsets found");
    assert!(centred.is_empty(), "laid out by offsets but centred in their frame: {centred:?}");
}

#[test]
fn a_stack_framed_without_its_leading_edge_is_found() {
    let slider = "ZStack(alignment: .leading) {\n    Capsule().frame(width: 10, height: 2).offset(x: 4)\n}\n.frame(width: w, height: 14)\n";
    assert_eq!(centred_offset_stacks(slider), (1, vec![1]));
    let held = slider.replace("height: 14)", "height: 14, alignment: .leading)");
    assert_eq!(centred_offset_stacks(&held), (1, vec![]));
    // past a comment between them
    let commented = slider.replace("}\n.frame", "}\n// why\n.frame");
    assert_eq!(centred_offset_stacks(&commented), (1, vec![1]));
    // no offsets: whatever frames it, nothing to say
    let plain = "ZStack(alignment: .leading) {\n    Text(\"a\")\n}\n.frame(width: w, height: 14)\n";
    assert_eq!(centred_offset_stacks(plain), (0, vec![]));
}
