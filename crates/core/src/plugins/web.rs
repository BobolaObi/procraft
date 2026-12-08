//! Web-view panels as the interfaces show them (`docs/plugins/v2.md`, Interface): a version 2
//! plugin's own page (`craft_plugin_host::web`) in the platform's web view, every request it makes
//! answered here, and messages both ways.

use craft_plugin_host::web;

use super::Plugins;

/// The scheme the iPad's web view serves a plugin's pages under (WKWebView can't serve https
/// itself); the host is the same as over https.
pub const WEB_PANEL_SCHEME: &str = "craft-plugin";

/// A web-view panel a version 2 plugin shows, as the interface shows it: under a bar with its title
/// and Done, as a panel of rows shows, `width` by `height` points, its page loaded from `page_url`.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct WebPanel {
    /// The plugin whose it is.
    pub plugin: String,
    pub id: String,
    /// Its title; empty for none.
    pub title: String,
    pub width: f32,
    pub height: f32,
    /// The host its pages are served from (its own, under `.invalid`).
    pub origin_host: String,
    /// Its page, a path in the plugin's assets.
    pub page: String,
    /// Its page's address over https: `https://<origin_host>/<page>`, escaped (the iPad's has
    /// [`WEB_PANEL_SCHEME`] in place of https).
    pub page_url: String,
    /// The content policy its page carries now (the network as the person lets it).
    pub policy: String,
    /// The script to run in the page before its own (`craft.post`).
    pub bridge: String,
}

/// How the interface answers a request the panel's page makes.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum WebAnswer {
    /// One of its assets: these bytes, of this type (`Content-Type`), with this content policy
    /// (`Content-Security-Policy`).
    Asset { bytes: Vec<u8>, mime: String, policy: String },
    /// A path of its origin its assets don't hold: answered "not found", empty.
    Missing,
    /// Let out to the internet: the web view makes it itself.
    Network,
    /// Answered "forbidden", empty: a request it may not make.
    Blocked,
}

/// `path` as a URL's path: anything but letters, digits, `-._~/` escaped.
fn escaped(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The origin of `url` among plugin `host`'s two (https, or the iPad's scheme): the https one for
/// an address of neither.
fn origin_of(host: &str, url: &str) -> String {
    let own = format!("{WEB_PANEL_SCHEME}://{host}");
    if url.strip_prefix(&own).is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#'])) {
        own
    } else {
        format!("https://{host}")
    }
}

/// The plugin whose web panel shows, as its requests are answered.
struct Shown {
    host: std::sync::Arc<crate::plugin_host::HostShared>,
    /// The host its pages are served from.
    origin_host: String,
    /// The domains its page may reach: none until the person let it use the network, then those
    /// its manifest names.
    network: Option<Vec<String>>,
}

impl Plugins {
    /// The plugin whose web panel shows, if one does.
    fn web_shown(&self) -> Option<Shown> {
        let host = self.v2_panel_host()?;
        host.registry().web.as_ref()?;
        let store = host.store.as_deref();
        let allowed = store.is_some_and(|store| craft_plugin_host::network::Grant::read(store, &host.id).allowed);
        let network = if allowed { self.network_of(&host.id).map(|(_, domains)| domains) } else { None };
        let origin_host = web::asset_host(&host.id);
        Some(Shown { host, origin_host, network })
    }
}

#[uniffi::export]
impl Plugins {
    /// The web-view panel a version 2 plugin shows (`ui.web_panel`), if one does and no other panel
    /// is open. Read again as the app is woken: a new page, size or title, or the network let.
    pub fn web_panel(&self) -> Option<WebPanel> {
        if self.open_panel().is_some() {
            return None;
        }
        let Shown { host, origin_host, network } = self.web_shown()?;
        let registry = host.registry();
        let asked = &registry.web.as_ref()?.asked;
        Some(WebPanel {
            plugin: host.id.clone(),
            id: asked.id.clone(),
            title: asked.title.clone().unwrap_or_default(),
            width: asked.width,
            height: asked.height,
            page_url: format!("https://{origin_host}/{}", escaped(&asked.html)),
            origin_host,
            page: asked.html.clone(),
            policy: web::content_policy(network.as_deref()),
            bridge: web::BRIDGE.to_owned(),
        })
    }

    /// How to answer request `url` the web panel's page makes (every one, the page itself first):
    /// one of its assets, the internet (only https to the domains its manifest names, once the
    /// person let it), or nothing. Blocked if no web panel shows.
    pub fn web_panel_request(&self, url: String) -> WebAnswer {
        let Some(Shown { host, origin_host, network }) = self.web_shown() else { return WebAnswer::Blocked };
        match web::route(&origin_of(&origin_host, &url), network.as_deref(), &url) {
            web::Route::Asset(path) => {
                let read =
                    host.store.as_deref().and_then(|s| crate::plugin_v2::read_asset(s, &host.id, &host.version, &path));
                match read {
                    Some(bytes) => WebAnswer::Asset {
                        bytes,
                        mime: web::mime(&path).to_owned(),
                        policy: web::content_policy(network.as_deref()),
                    },
                    None => WebAnswer::Missing,
                }
            }
            web::Route::Network => WebAnswer::Network,
            web::Route::Blocked => WebAnswer::Blocked,
        }
    }

    /// Whether the web panel's page may go to `url` (a link, a form, a redirect, a new window): only
    /// to its own pages. False if no web panel shows.
    pub fn web_panel_navigates(&self, url: String) -> bool {
        let Some(shown) = self.web_shown() else { return false };
        web::navigates(&origin_of(&shown.origin_host, &url), &url)
    }

    /// The web panel's page started loading (or loading again): what its plugin posts waits for it.
    pub fn web_panel_loading(&self) {
        let Some(host) = self.v2_panel_host() else { return };
        if let Some(shown) = host.registry().web.as_mut() {
            shown.loading();
        }
    }

    /// The web panel's page loaded: the scripts that hand it what its plugin posted meanwhile, in
    /// order, to run in it now.
    pub fn web_panel_loaded(&self) -> Vec<String> {
        let Some(host) = self.v2_panel_host() else { return Vec::new() };
        let mut registry = host.registry();
        let Some(shown) = registry.web.as_mut() else { return Vec::new() };
        shown.posts.loaded().iter().map(|data| web::deliver_script(data)).collect()
    }

    /// What the plugin posted to its loaded page since this was last read, as scripts to run in it,
    /// in order (read as the app is woken).
    pub fn take_web_scripts(&self) -> Vec<String> {
        let Some(host) = self.v2_panel_host() else { return Vec::new() };
        let mut registry = host.registry();
        let Some(shown) = registry.web.as_mut() else { return Vec::new() };
        shown.ready.drain(..).map(|data| web::deliver_script(&data)).collect()
    }

    /// The web panel's page posted `text` (`craft.post`): told to its plugin as a `web` message.
    /// False if no web panel shows or it is too big.
    pub fn web_panel_message(&self, text: String) -> bool {
        let Some(host) = self.v2_panel_host() else { return false };
        let Some(panel) = host.registry().web.as_ref().map(|w| w.asked.id.clone()) else { return false };
        let Ok(message) = web::web_message(&panel, &text) else { return false };
        host.post(message);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_s_path_is_escaped_and_either_scheme_is_its_origin() {
        assert_eq!(escaped("ui/panel one.html"), "ui/panel%20one.html");
        assert_eq!(escaped("ä.html"), "%C3%A4.html");
        let host = web::asset_host("jane.hello");
        assert_eq!(
            origin_of(&host, "craft-plugin://jane.hello.plugin.invalid/a.html"),
            "craft-plugin://jane.hello.plugin.invalid"
        );
        assert_eq!(origin_of(&host, "https://jane.hello.plugin.invalid/a.html"), "https://jane.hello.plugin.invalid");
        assert_eq!(
            origin_of(&host, "craft-plugin://jane.hello.plugin.invalid.example.com/"),
            "https://jane.hello.plugin.invalid",
            "a host that only starts as its own"
        );
    }
}
