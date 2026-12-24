//! `pictures.*`: the pictures laid in the artwork's own space, over the art and round it (see
//! `board.rs`), listed, added, changed and arranged by hand. Their pixels never pass through the
//! plugin: it names a file in its own folder, a layer or the canvas, and the app reads it.
// i18n: literal file (what a plugin is answered with, for its author to read)

use std::sync::Arc;
use std::time::Instant;

use procraft_engine::board::{self, BoardPicture};
use procraft_engine::geom::Affine;
use serde_json::{Value, json};

use super::{
    Answer, ApiError, MOST_FILE, arg, data_path, flag, opt_number, opt_text, text, unbase64, whole, write_whole,
};
use crate::board::{Kept, NotAdded, Order, Setting};
use crate::plugin_host::HostState;

/// The most bytes of a picture's file read from the plugin's folder.
const MOST_PICTURE: usize = 256 << 20;

pub(super) fn call(state: &mut HostState, method: &str, args: &Value) -> Answer {
    match method {
        "pictures.list" => list(state),
        "pictures.add" => add(state, args),
        "pictures.set" => {
            let (ids, set) = (ids(args)?, setting(args)?);
            let session = state.changing().ok_or_else(ApiError::no_document)?;
            Ok(json!({ "changed": session.board_set(&ids, &set) }))
        }
        "pictures.order" => {
            let ids = ids(args)?;
            let to = match text(args, "to")? {
                "front" => Order::Front,
                "forward" => Order::Forward,
                "backward" => Order::Backward,
                "back" => Order::Back,
                _ => return Err(ApiError::bad("`to` is front, forward, backward or back")),
            };
            let session = state.changing().ok_or_else(ApiError::no_document)?;
            Ok(json!({ "changed": session.board_order(&ids, to) }))
        }
        "pictures.remove" => {
            let ids = ids(args)?;
            let session = state.changing().ok_or_else(ApiError::no_document)?;
            Ok(json!({ "removed": session.board_remove(&ids) }))
        }
        "pictures.select" => {
            let ids = ids(args)?;
            let session = state.reading().ok_or_else(ApiError::no_document)?;
            let selected = session.board_pick(&ids);
            session.shared.lock().told_board();
            Ok(json!({ "selected": selected }))
        }
        "pictures.save" => {
            let (id, path) = (whole(args, "id")?, data_path(state, args)?);
            let session = state.reading().ok_or_else(ApiError::no_document)?;
            let started = Instant::now();
            let png = session.board_png(id).ok_or_else(|| ApiError::not_found("no such picture"));
            let saved = png.and_then(|png| {
                write_whole(&path, &png).map_err(|e| ApiError::refused(format!("it couldn't be written: {e}")))
            });
            state.not_counted(started.elapsed());
            saved.map(|()| json!({}))
        }
        "pictures.arrange" => {
            let on = flag(args, "on")?.ok_or_else(|| ApiError::bad("`on` must be true or false"))?;
            let (crop, several) = (flag(args, "crop")?.unwrap_or(false), flag(args, "several")?.unwrap_or(false));
            let session = state.reading().ok_or_else(ApiError::no_document)?;
            let plugin = on.then(|| Arc::clone(&state.shared));
            if !session.board_arrange(plugin, crop, several) {
                return Err(nowhere());
            }
            Ok(json!({ "arranging": on }))
        }
        _ => Err(ApiError::new("unknown_method", format!("this app has no method `{method}`"))),
    }
}

fn nowhere() -> ApiError {
    ApiError::refused("pictures are laid on a flat canvas of the app's own")
}

fn described(p: &BoardPicture) -> Value {
    json!({
        "id": p.id, "size": p.size, "matrix": p.place, "opacity": p.opacity, "saturation": p.saturation,
        "crop": p.crop, "keep_shape": p.keep_shape,
    })
}

fn list(state: &HostState) -> Answer {
    let session = state.reading().ok_or_else(ApiError::no_document)?;
    let (pictures, selected) = session.board_pictures();
    let (shown, arranging) = {
        let st = session.shared.lock();
        (st.board.on, st.board.arranging.is_some())
    };
    let pictures: Vec<Value> = pictures.iter().map(described).collect();
    Ok(json!({
        "pictures": pictures, "selected": selected, "shown": shown, "arranging": arranging,
        "most": board::MOST_PICTURES,
    }))
}

/// `args.ids`, or the one `args.id`.
fn ids(args: &Value) -> Result<Vec<u64>, ApiError> {
    if arg(args, "id").is_some() {
        return Ok(vec![whole(args, "id")?]);
    }
    let listed = arg(args, "ids").and_then(Value::as_array).ok_or_else(|| ApiError::bad("`ids` is a list"))?;
    listed.iter().map(|id| id.as_u64().ok_or_else(|| ApiError::bad("`ids` is a list of pictures' ids"))).collect()
}

/// `N` numbers as `args.name`, if it is given.
pub(super) fn numbers<const N: usize>(args: &Value, name: &str) -> Result<Option<[f32; N]>, ApiError> {
    let Some(given) = arg(args, name) else { return Ok(None) };
    let bad = || ApiError::bad(format!("`{name}` is a list of {N} numbers"));
    let listed = given.as_array().filter(|l| l.len() == N).ok_or_else(bad)?;
    let mut out = [0.0; N];
    for (to, from) in out.iter_mut().zip(listed) {
        *to = from.as_f64().filter(|n| n.is_finite()).ok_or_else(bad)? as f32;
    }
    Ok(Some(out))
}

fn matrix(args: &Value, name: &str) -> Result<Option<Affine>, ApiError> {
    let given = numbers::<6>(args, name)?.map(board::map_of);
    if given.is_some_and(|m| !board::places(m)) {
        return Err(ApiError::bad(format!("`{name}` is a map that can be turned back: [a, b, c, d, e, f]")));
    }
    Ok(given)
}

fn setting(args: &Value) -> Result<Setting, ApiError> {
    Ok(Setting {
        place: matrix(args, "matrix")?,
        by: matrix(args, "by")?,
        opacity: opt_number(args, "opacity")?.map(|v| v as f32),
        saturation: opt_number(args, "saturation")?.map(|v| v as f32),
        crop: numbers::<4>(args, "crop")?,
        keep_shape: flag(args, "keep_shape")?,
    })
}

/// `pictures.add`: the picture read from where the plugin says, its time not counted against it.
fn add(state: &mut HostState, args: &Value) -> Answer {
    let set = setting(args)?;
    let size = numbers::<2>(args, "size")?;
    if size.is_some_and(|s| s.iter().any(|v| *v < 1.0)) {
        return Err(ApiError::bad("`size` is the picture's width and height, pixels"));
    }
    let also = flag(args, "more")?.unwrap_or(false);
    // (one read off the artwork is read inside the step it is laid in, which waits for the pen: the
    // read would cut a stroke being drawn short)
    if arg(args, "path").is_none() && arg(args, "data").is_none() {
        state.changing().ok_or_else(ApiError::no_document)?;
    }
    let started = Instant::now();
    let kept = read(state, args);
    state.not_counted(started.elapsed());
    let kept = kept?;
    let session = state.changing().ok_or_else(ApiError::no_document)?;
    let picked = opt_text(args, "path")?.and_then(|path| state.shared.picked_sizes.lock().ok()?.get(path).copied());
    let size = size.or(picked);
    let shown = kept.size;
    let id = session.board_add(kept, size, &set, also).map_err(|e| match e {
        NotAdded::Full => ApiError::refused(format!("an artwork has at most {} pictures", board::MOST_PICTURES)),
        NotAdded::Nowhere => nowhere(),
    })?;
    Ok(json!({ "id": id, "size": size.unwrap_or(shown) }))
}

fn read(state: &HostState, args: &Value) -> Result<Kept, ApiError> {
    let picture = || ApiError::bad("it isn't a picture the app reads (PNG, JPEG, WebP, GIF or BMP), or it is too big");
    if opt_text(args, "path")?.is_some() {
        let path = data_path(state, args)?;
        let bytes = crate::plugin_file::read_capped(&path, MOST_PICTURE);
        return crate::board::kept(bytes.ok_or_else(|| ApiError::not_found("no such file"))?).ok_or_else(picture);
    }
    if let Some(data) = opt_text(args, "data")? {
        let bytes = unbase64(data).filter(|b| b.len() <= MOST_FILE);
        return crate::board::kept(bytes.ok_or_else(|| ApiError::bad("`data` is base64"))?).ok_or_else(picture);
    }
    let session = state.reading().ok_or_else(ApiError::no_document)?;
    if flag(args, "canvas")?.unwrap_or(false) {
        return session.board_of_canvas().ok_or_else(|| ApiError::refused("the canvas can't be read now"));
    }
    if arg(args, "layer").is_some() {
        let id = whole(args, "layer")?;
        return session.board_of_layer(id).ok_or_else(|| ApiError::not_found("nothing is painted on that layer"));
    }
    Err(ApiError::bad("one of `path`, `data`, `layer` and `canvas` says where the picture is"))
}
