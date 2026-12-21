//! Embeds `pictures/recipes.tsv` (a digest, a name, its use, its group and its numbers a row) made
//! into a table of the recipes the plugin draws pictures from when it loads (`src/grain.rs`). The
//! pictures drawn as PNGs (`pictures/map.tsv`) aren't embedded: `tools/brush_pictures` packs them
//! into `assets/pictures.bin`, which the plugin reads at run time (`src/pictures.rs`), so its module
//! stays well under the app's cap on one.

use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=pictures/recipes.tsv");
    let dir = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("pictures");
    let recipes = fs::read_to_string(dir.join("recipes.tsv")).unwrap_or_default();
    let mut out = String::from("&[\n");
    for line in recipes.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        assert!(f.len() == 6 && f[0].len() == 32, "a row of recipes.tsv: {line}");
        let numbers: Vec<String> = (f[4].split(' '))
            .map(|kv| {
                let (k, v) = kv.split_once('=').unwrap_or_else(|| panic!("a number in recipes.tsv: {kv}"));
                assert!(v.parse::<f64>().is_ok_and(f64::is_finite), "a number in recipes.tsv: {kv}");
                format!("{k}: {v}_f64")
            })
            .collect();
        out += &format!(
            "    Grown {{ digest: [{}], used: {}, recipe: Recipe {{ {}, ..Recipe::DEFAULT }} }},\n",
            bytes_of(f[0], line).join(", "),
            use_of(f[2]),
            numbers.join(", "),
        );
    }
    out += "]\n";
    let made = env::var("OUT_DIR").unwrap();
    fs::write(Path::new(&made).join("recipes.rs"), out).unwrap();
    // the digests and uses alone of the pictures in the asset: an import, run on a copy of the code
    // that reads no assets, says which pictures a code names that the plugin doesn't have
    println!("cargo:rerun-if-changed=pictures/map.tsv");
    let map = fs::read_to_string(dir.join("map.tsv")).unwrap_or_default();
    let mut out = String::from("&[\n");
    for line in map.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        assert!(f.len() == 4 && f[0].len() == 32, "a row of map.tsv: {line}");
        out += &format!("    ([{}], {}),\n", bytes_of(f[0], line).join(", "), use_of(f[2]));
    }
    out += "]\n";
    fs::write(Path::new(&made).join("carried.rs"), out).unwrap();
}

fn use_of(kind: &str) -> &'static str {
    match kind {
        "pattern-mono" => "Use::Tip",
        "pattern-colour" => "Use::ColourTip",
        "texture" => "Use::Texture",
        "blur" => "Use::Blur",
        other => panic!("a use in recipes.tsv: {other}"),
    }
}

fn bytes_of(digest: &str, line: &str) -> Vec<String> {
    (0..16)
        .map(|i| format!("0x{}", &digest[2 * i..2 * i + 2]))
        .inspect(|b| assert!(u8::from_str_radix(&b[2..], 16).is_ok(), "a digest: {line}"))
        .collect()
}
