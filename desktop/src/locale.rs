//! The app's language: the one picked in Advanced settings (Language), else the system's; for one
//! run, `PROCRAFT_LANGUAGE`'s over both.

/// The language as the app starts, `picked` the one kept from Advanced settings (none: System).
pub fn configure(picked: Option<&str>) {
    procraft_core::configure_app_language(at_start(std::env::var("PROCRAFT_LANGUAGE").ok(), picked, system_languages));
}

/// The language `picked` in Advanced settings (none: System), at once: the words shown next follow it.
pub fn follow(picked: Option<&str>) {
    procraft_core::configure_app_language(procraft_core::languages_to_follow(picked, system_languages));
}

/// The languages the app starts in: `run`'s (`PROCRAFT_LANGUAGE`, for one run), else `picked`,
/// else the `system`'s.
fn at_start(run: Option<String>, picked: Option<&str>, system: impl FnOnce() -> Vec<String>) -> Vec<String> {
    match run.filter(|tag| !tag.trim().is_empty()) {
        Some(tag) => vec![tag],
        None => procraft_core::languages_to_follow(picked, system),
    }
}

#[cfg(target_os = "linux")]
fn system_languages() -> Vec<String> {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()));
    if locale.as_deref().is_some_and(|name| matches!(name.split('.').next(), Some("C" | "POSIX"))) {
        return Vec::new();
    }
    let preferred = std::env::var("LANGUAGE").unwrap_or_default();
    preferred.split(':').filter(|tag| !tag.is_empty()).map(str::to_owned).chain(locale).collect()
}

#[cfg(target_os = "macos")]
fn system_languages() -> Vec<String> {
    objc2_foundation::NSLocale::preferredLanguages().to_vec().iter().map(|tag| tag.to_string()).collect()
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn system_languages() -> Vec<String> {
    use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    use windows::core::PWSTR;

    let (mut count, mut len) = (0, 0);
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut len) }.is_err() {
        return Vec::new();
    }
    let mut tags = vec![0_u16; len as usize];
    // The buffer has the size requested by the first call, including the terminating nulls.
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, Some(PWSTR(tags.as_mut_ptr())), &mut len) }
        .is_err()
    {
        return Vec::new();
    }
    tags.split(|unit| *unit == 0).take_while(|tag| !tag.is_empty()).map(String::from_utf16_lossy).collect()
}

#[cfg(test)]
mod tests {
    use super::at_start;

    /// As the app starts: the language picked in Advanced settings over the system's, and
    /// `PROCRAFT_LANGUAGE` over both; System (none picked) the system's.
    #[test]
    fn the_picked_language_is_read_at_start_over_the_system_s() {
        let system = || vec!["fr-FR".to_owned(), "en-US".to_owned()];
        assert_eq!(at_start(None, Some("en"), system), ["en"]);
        assert_eq!(at_start(None, Some("ja"), system), ["ja"]);
        assert_eq!(at_start(None, None, system), ["fr-FR", "en-US"]);
        assert_eq!(at_start(Some("de".to_owned()), Some("en"), system), ["de"]);
        assert_eq!(at_start(Some(" ".to_owned()), Some("en"), system), ["en"]);
    }
}
