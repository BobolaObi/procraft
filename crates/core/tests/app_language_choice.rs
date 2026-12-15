//! The language picked in the app's settings over the system's: its words, a bundled plugin's
//! too, the system's again for System, and the row showing what was kept. (A test of its own: the
//! language is the whole program's, and the core's other tests read English.)

#![allow(clippy::expect_used, clippy::unwrap_used)]

use procraft_core::{Plugins, configure_app_language, language_choices, language_chosen, languages_to_follow, tr};

const VIEW_TOOLS: &str = "io.github.artcraftandroid.view-tools";

/// The name the Plugins page gives the view tools plugin the app comes with, read into a store of
/// its own in the language set now.
fn view_tools_name(case: &str) -> String {
    let dir = std::env::temp_dir().join(format!("procraft-language-choice-{case}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let plugins = Plugins::with_bundled(dir.to_string_lossy().into_owned());
    let name = plugins.plugins().into_iter().find(|p| p.id == VIEW_TOOLS).expect("it comes with the app").name;
    drop(plugins);
    let _ = std::fs::remove_dir_all(&dir);
    name
}

/// What the app follows with `picked` kept in its settings (none: System) on a German system.
fn follow(picked: Option<&str>) {
    configure_app_language(languages_to_follow(picked, || vec!["de-DE".to_owned(), "en-US".to_owned()]));
}

#[test]
fn a_language_picked_in_the_settings_wins_over_the_system_s_until_system_is_picked() {
    // System, as the app starts out: the German system's words
    follow(None);
    assert_eq!(tr("Layers"), "Ebenen");
    assert_eq!(view_tools_name("system"), "Ansichtswerkzeuge");

    // French picked: the app's words and a bundled plugin's in French
    follow(Some("fr"));
    assert_eq!(tr("Layers"), "Calques");
    assert_eq!(view_tools_name("fr"), "Outils d'affichage");

    // English picked on the German system: English, the plugin's too
    follow(Some("en"));
    assert_eq!(tr("Layers"), "Layers");
    assert_eq!(view_tools_name("en"), "View tools");

    // System picked again: the system's German once more
    follow(None);
    assert_eq!(tr("Layers"), "Ebenen");
    assert_eq!(view_tools_name("system-again"), "Ansichtswerkzeuge");

    // each choice the row offers, kept and read back, shows as itself and gives its own words
    let choices = language_choices();
    for (i, choice) in choices.iter().enumerate() {
        assert_eq!(language_chosen(vec![choice.tag.clone()]), Some(i as u32), "{}", choice.tag);
        follow(Some(&choice.tag));
        assert_eq!(tr("Layers") == "Layers", choice.tag == "en", "{}: {}", choice.tag, tr("Layers"));
    }
    assert_eq!(language_chosen(Vec::new()), None);
}
