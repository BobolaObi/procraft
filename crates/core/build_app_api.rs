//! The generated part of plugins' app API: every method the app's own screens call on a canvas
//! session and on the plugins (their UniFFI exports), read from the source as the core is built and
//! written as a call table (`$OUT_DIR/app_api.rs`, included by `src/app_api.rs`), each method
//! `app.<object>.<method>` with its arguments and answer as JSON. These may change with the app;
//! the hand-written methods (`docs/plugins/v2.md`) keep their promise.
//!
//! In it: methods whose arguments and answer JSON carries as they are (true or false, numbers,
//! text, and lists and optional values of them; an answer may be a `Result` whose error becomes
//! the call's). Left out, each with why (`app.api` lists them): methods with other types, and
//! those named in `LEFT_OUT` (the platform's, the interface's own queues, the plugins' list).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use quote::ToTokens;

/// The types whose methods are in it, and the name plugins call each by.
const OBJECTS: [(&str, &str); 2] = [("CanvasSession", "canvas"), ("Plugins", "plugins")];

/// Methods left out by name (`<object>.<method>`; a name ending in `*` is a beginning), and why.
const LEFT_OUT: &[(&str, &str)] = &[
    ("canvas.attach_window", "the platform's window"),
    ("canvas.detach_window", "the platform's window"),
    ("canvas.resize_window", "the platform's window"),
    ("canvas.draw_without_window", "the platform's window"),
    ("canvas.trim_memory", "the platform's"),
    ("canvas.release_canvas", "the platform's window"),
    ("canvas.prepare_offscreen", "the platform's window"),
    ("canvas.attach_projection", "the platform's second screen"),
    ("canvas.detach_projection", "the platform's second screen"),
    ("canvas.resize_projection", "the platform's second screen"),
    ("canvas.set_display_scale", "the platform's screen"),
    ("canvas.set_refresh_rate", "the platform's screen"),
    ("canvas.set_wide_colour", "the platform's screen"),
    ("canvas.follow_screen_turn", "the platform's screen"),
    ("canvas.made_with_screen_turned", "the platform's screen"),
    ("canvas.set_orientation_memory", "the platform's screen"),
    ("canvas.set_room_insets", "the interface's own layout"),
    ("canvas.set_fit_insets", "the interface's own layout"),
    ("canvas.set_interface_size", "the interface's own layout"),
    ("canvas.touch_deadline", "the interface's own timing"),
    ("canvas.stop_autosave", "the app's own saving"),
    ("canvas.reopened_after_loss", "the app's own saving"),
    ("canvas.take_*", "what the interface takes to show"),
    ("plugins.take_*", "what the interface takes to show"),
    ("plugins.set_on", "the plugins' list, the person's"),
    ("plugins.install", "the plugins' list, the person's"),
    ("plugins.remove", "the plugins' list, the person's"),
    ("plugins.move_plugin", "the plugins' list, the person's"),
    ("plugins.read_kept", "the plugins' list, the person's"),
    ("plugins.set_switch", "another plugin's settings, the person's"),
    ("plugins.set_slider", "another plugin's settings, the person's"),
    ("plugins.set_texture", "another plugin's settings, the person's"),
    ("plugins.set_sound_file", "another plugin's settings, the person's"),
    ("plugins.set_picture_file", "another plugin's settings, the person's"),
    ("plugins.clear_file", "another plugin's settings, the person's"),
    ("plugins.set_folder", "another plugin's settings, the person's"),
    ("plugins.set_restricted", "Restricted mode, the person's"),
    ("plugins.answer_safe_mode", "safe mode, the person's"),
    ("plugins.set_foreground", "the platform's"),
    ("plugins.file_picked", "the platform's pickers"),
    ("plugins.folder_picked", "the platform's pickers"),
    ("plugins.video_exported", "the app's own news"),
    ("plugins.run_command", "plugins' own actions (commands.run runs the app's)"),
    ("plugins.dispatch", "the dispatcher (commands.wrap and commands.replace)"),
    ("plugins.command_done", "the dispatcher (commands.wrap and commands.replace)"),
    ("plugins.close_panel", "another plugin's panel"),
    ("plugins.keep_clear", "the plugins' list, the person's"),
];

/// A method of one of [`OBJECTS`].
struct Method {
    object: &'static str,
    name: String,
    /// Each argument's name and type, as written.
    args: Vec<(String, String)>,
    /// Its answer's type, as written (`()` for none).
    answer: String,
    /// The `#[cfg(...)]`s it is built under (its impl's and its own).
    cfgs: Vec<String>,
    /// The first paragraph of its documentation.
    doc: String,
}

/// The table written to `out` from the source in `src`.
pub fn write(src: &Path, out: &Path) {
    let mut files = Vec::new();
    rust_files(src, &mut files);
    files.sort();
    let mut methods = Vec::new();
    for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        if !text.contains("uniffi::export") {
            continue;
        }
        match syn::parse_file(&text) {
            Ok(parsed) => gather(&parsed.items, &[], &mut methods),
            Err(e) => println!("cargo:warning=the app API passed over {}: {e}", file.display()),
        }
    }
    methods.sort_by(|a, b| (a.object, &a.name).cmp(&(b.object, &b.name)));
    methods.dedup_by(|a, b| a.object == b.object && a.name == b.name && a.cfgs == b.cfgs);
    let code = table(&methods);
    // (written only when it changes: what includes it isn't built again for nothing)
    if std::fs::read_to_string(out).ok().as_deref() != Some(code.as_str())
        && let Err(e) = std::fs::write(out, code)
    {
        println!("cargo:warning=writing {}: {e}", out.display());
        std::process::exit(1);
    }
}

/// Every `.rs` file under `dir` but tests'.
fn rust_files(dir: &Path, into: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "tests" {
                rust_files(&path, into);
            }
        } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
            into.push(path);
        }
    }
}

/// Whether `attrs` hold `#[path]` (as written, e.g. `uniffi::export`).
fn has(attrs: &[syn::Attribute], path: &str) -> bool {
    attrs.iter().any(|a| a.path().to_token_stream().to_string().replace(' ', "") == path)
}

/// The `#[cfg(...)]`s among `attrs`; none if one is `#[cfg(test)]` (then `None`).
fn cfgs(attrs: &[syn::Attribute]) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for a in attrs.iter().filter(|a| a.path().is_ident("cfg")) {
        let text = a.to_token_stream().to_string();
        if text.replace(' ', "") == "#[cfg(test)]" {
            return None;
        }
        out.push(text);
    }
    Some(out)
}

/// The methods of [`OBJECTS`] exported in `items` (and the modules in them), under `outer` cfgs.
fn gather(items: &[syn::Item], outer: &[String], into: &mut Vec<Method>) {
    for item in items {
        match item {
            syn::Item::Mod(m) => {
                let (Some(inner), Some(more)) = (&m.content, cfgs(&m.attrs)) else { continue };
                let cfgs: Vec<String> = outer.iter().cloned().chain(more).collect();
                gather(&inner.1, &cfgs, into);
            }
            syn::Item::Impl(imp) if imp.trait_.is_none() && has(&imp.attrs, "uniffi::export") => {
                let syn::Type::Path(path) = &*imp.self_ty else { continue };
                let Some(last) = path.path.segments.last() else { continue };
                let Some(&(_, object)) = OBJECTS.iter().find(|(ty, _)| last.ident == ty) else { continue };
                let Some(more) = cfgs(&imp.attrs) else { continue };
                let impl_cfgs: Vec<String> = outer.iter().cloned().chain(more).collect();
                for inner in &imp.items {
                    if let syn::ImplItem::Fn(f) = inner
                        && let Some(method) = method(object, f, &impl_cfgs)
                    {
                        into.push(method);
                    }
                }
            }
            _ => {}
        }
    }
}

/// `f` as a method of `object`, if it is one plugins could call: public, on `&self`, no
/// constructor, nothing generic.
fn method(object: &'static str, f: &syn::ImplItemFn, impl_cfgs: &[String]) -> Option<Method> {
    if !matches!(f.vis, syn::Visibility::Public(_))
        || has(&f.attrs, "uniffi::constructor")
        || has(&f.attrs, "uniffi::method")
        || !f.sig.generics.params.is_empty()
        || f.sig.asyncness.is_some()
    {
        return None;
    }
    let mut inputs = f.sig.inputs.iter();
    match inputs.next() {
        Some(syn::FnArg::Receiver(r)) if r.reference.is_some() && r.mutability.is_none() => {}
        _ => return None,
    }
    let mut args = Vec::new();
    for input in inputs {
        let syn::FnArg::Typed(typed) = input else { return None };
        let syn::Pat::Ident(name) = &*typed.pat else { return None };
        let name = name.ident.to_string();
        args.push((name.trim_start_matches("r#").trim_start_matches('_').to_owned(), written(&typed.ty)));
    }
    let answer = match &f.sig.output {
        syn::ReturnType::Default => "()".to_owned(),
        syn::ReturnType::Type(_, ty) => written(ty),
    };
    let cfgs: Vec<String> = impl_cfgs.iter().cloned().chain(cfgs(&f.attrs)?).collect();
    let mut doc = String::new();
    for a in f.attrs.iter().filter(|a| a.path().is_ident("doc")) {
        if let syn::Meta::NameValue(nv) = &a.meta
            && let syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) = &nv.value
        {
            let line = s.value();
            let line = line.trim();
            if line.is_empty() {
                if !doc.is_empty() {
                    break;
                }
                continue;
            }
            if !doc.is_empty() {
                doc.push(' ');
            }
            doc.push_str(line);
        }
    }
    Some(Method { object, name: f.sig.ident.to_string(), args, answer, cfgs, doc })
}

/// A type as written, without spaces (`Vec<f32>`, `&str`).
fn written(ty: &syn::Type) -> String {
    ty.to_token_stream().to_string().replace(' ', "")
}

/// Whether JSON carries `ty` as it is.
fn json(ty: &str) -> bool {
    matches!(ty, "bool" | "u8" | "u16" | "u32" | "u64" | "i8" | "i16" | "i32" | "i64" | "f32" | "f64" | "String")
        || within(ty, "Vec<").is_some_and(json)
        || within(ty, "Option<").is_some_and(json)
}

/// What `ty` holds if it is `<outer>…>`.
fn within<'a>(ty: &'a str, outer: &str) -> Option<&'a str> {
    ty.strip_prefix(outer)?.strip_suffix('>')
}

/// What an answer of `ty` holds if it is a `Result` with an error: the value's type.
fn result(ty: &str) -> Option<&str> {
    let inner = within(ty, "Result<")?;
    let (value, _) = inner.rsplit_once(',')?;
    Some(value)
}

/// Why `m` is left out, if it is.
fn left_out(m: &Method) -> Option<String> {
    let full = format!("{}.{}", m.object, m.name);
    for (name, why) in LEFT_OUT {
        let hit = match name.strip_suffix('*') {
            Some(start) => full.starts_with(start),
            None => full == *name,
        };
        if hit {
            return Some((*why).to_owned());
        }
    }
    for (arg, ty) in &m.args {
        if ty != "&str" && !json(ty) {
            return Some(format!("`{arg}` is a {ty}, which JSON doesn't carry as it is"));
        }
    }
    let answer = result(&m.answer).unwrap_or(&m.answer);
    if answer != "()" && !json(answer) {
        return Some(format!("its answer is a {}, which JSON doesn't carry as it is", m.answer));
    }
    None
}

/// `text` as a Rust string literal.
fn literal(text: &str) -> String {
    format!("{text:?}")
}

/// The call table: `methods()` (every method, its arguments, answer and words), `left_out()` (the
/// rest, with why), and a `call_<object>` for each object.
fn table(methods: &[Method]) -> String {
    let mut out = String::from(
        "// Written by crates/core/build_app_api.rs from the exported methods as the core is built: not to edit.\n\n",
    );
    out.push_str("/// The methods in it (`app.<object>.<method>`).\n");
    // (pushed one by one: each may be built only under its own cfgs)
    out.push_str("#[allow(clippy::vec_init_then_push)]\n");
    out.push_str("pub(crate) fn methods() -> Vec<ApiMethod> {\n    let mut all = Vec::new();\n");
    for m in methods.iter().filter(|m| left_out(m).is_none()) {
        let args: Vec<String> = m
            .args
            .iter()
            .map(|(n, t)| format!("({}, {})", literal(n), literal(&t.replace("&str", "String"))))
            .collect();
        for cfg in &m.cfgs {
            let _ = writeln!(out, "    {cfg}");
        }
        let _ = writeln!(
            out,
            "    all.push(ApiMethod {{ name: {}, args: &[{}], answer: {}, doc: {} }});",
            literal(&format!("app.{}.{}", m.object, m.name)),
            args.join(", "),
            literal(&m.answer),
            literal(&m.doc),
        );
    }
    out.push_str("    all\n}\n\n");
    out.push_str("/// The methods left out of it, each with why.\n");
    out.push_str("pub(crate) fn left_out() -> Vec<(&'static str, &'static str)> {\n    vec![\n");
    for m in methods {
        if let Some(why) = left_out(m) {
            let _ = writeln!(out, "        ({}, {}),", literal(&format!("app.{}.{}", m.object, m.name)), literal(&why));
        }
    }
    out.push_str("    ]\n}\n");
    for (ty, object) in OBJECTS {
        let callable: Vec<&Method> = methods.iter().filter(|m| m.object == object && left_out(m).is_none()).collect();
        let _ = writeln!(
            out,
            "\n/// Method `method` of the {object} called on `on` with `args`; none if it has no such method."
        );
        let _ = writeln!(
            out,
            "pub(crate) fn call_{object}(on: &crate::{ty}, method: &str, args: &serde_json::Value) -> Option<Result<serde_json::Value, String>> {{"
        );
        out.push_str("    Some(match method {\n");
        for m in &callable {
            for cfg in &m.cfgs {
                let _ = writeln!(out, "        {cfg}");
            }
            let _ = writeln!(out, "        {} => {object}_{}(on, args),", literal(&m.name), m.name);
        }
        out.push_str("        _ => return None,\n    })\n}\n");
        for m in &callable {
            out.push('\n');
            for cfg in &m.cfgs {
                let _ = writeln!(out, "{cfg}");
            }
            let _ = writeln!(
                out,
                "fn {object}_{}(on: &crate::{ty}, args: &serde_json::Value) -> Result<serde_json::Value, String> {{",
                m.name
            );
            let mut passed = Vec::new();
            for (name, ty) in &m.args {
                let local = format!("a_{name}");
                if ty == "&str" {
                    let _ = writeln!(out, "    let {local}: String = arg(args, {})?;", literal(name));
                    passed.push(format!("&{local}"));
                } else {
                    let _ = writeln!(out, "    let {local}: {ty} = arg(args, {})?;", literal(name));
                    passed.push(local);
                }
            }
            if m.args.is_empty() {
                out.push_str("    let _ = args;\n");
            }
            let call = format!("on.{}({})", m.name, passed.join(", "));
            let call = if result(&m.answer).is_some() { format!("{call}.map_err(|e| e.to_string())?") } else { call };
            // (an answer of none is null)
            if result(&m.answer).unwrap_or(&m.answer) == "()" {
                let _ = writeln!(out, "    {call};\n    Ok(serde_json::Value::Null)");
            } else {
                let _ = writeln!(out, "    answer({call})");
            }
            out.push_str("}\n");
        }
    }
    out
}
