// Chrome's state files, and this app's own lists, are plain JSON. Numbers and
// the order of keys are kept exactly as they were read.
use crate::util::*;
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub type Obj = Map<String, Value>;

// A file that is missing or empty is an empty list. One that cannot be read
// is an error, so it is never mistaken for empty and written over.
pub fn read(path: &Path) -> Res<Obj> {
    if !path.exists() {
        return Ok(Obj::new());
    }
    let bytes = fs::read(path).map_err(text)?;
    parse(&bytes).map_err(|e| format!("{} could not be read: {e}", file_name(path)))
}

pub fn parse(bytes: &[u8]) -> Res<Obj> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    if bytes.is_empty() {
        return Ok(Obj::new());
    }
    match serde_json::from_slice(bytes).map_err(text)? {
        Value::Object(map) => Ok(map),
        _ => Err("it does not hold a list".into()),
    }
}

// For the app's own lists. A damaged one is moved aside, never written over;
// one that is only busy is waited for, and then is an error.
pub fn read_own(path: &Path, set_aside: &mut Option<PathBuf>) -> Res<Obj> {
    let mut tries = 0;
    let bytes = loop {
        if !path.exists() {
            return Ok(Obj::new());
        }
        match fs::read(path) {
            Ok(bytes) => break bytes,
            Err(error) if tries >= 10 => return Err(text(error)),
            Err(_) => tries += 1,
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if !bytes.is_empty() {
        if let Ok(map) = parse(&bytes) {
            return Ok(map);
        }
    }
    let aside = PathBuf::from(format!("{}.damaged-{}", path.display(), now_stamp_ms()));
    fs::rename(path, &aside).map_err(text)?;
    *set_aside = Some(aside);
    Ok(Obj::new())
}

pub fn write(path: &Path, data: &Obj) -> Res<()> {
    write_whole(path, &serde_json::to_vec(data).map_err(text)?)
}

// The object at key, made when it is missing.
pub fn child<'a>(parent: &'a mut Obj, key: &str) -> &'a mut Obj {
    let slot = parent.entry(key).or_insert_with(|| Value::Object(Obj::new()));
    if !slot.is_object() {
        *slot = Value::Object(Obj::new());
    }
    slot.as_object_mut().expect("made an object just above")
}

pub fn child_at<'a>(root: &'a mut Obj, keys: &[&str]) -> &'a mut Obj {
    keys.iter().fold(root, |node, key| child(node, key))
}

pub fn at<'a>(root: &'a Obj, keys: &[&str]) -> Option<&'a Obj> {
    keys.iter().try_fold(root, |node, key| node.get(*key)?.as_object())
}

pub fn text_at(d: &Obj, key: &str) -> Option<String> {
    match d.get(key)? {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

pub fn str_or(d: &Obj, key: &str, fallback: &str) -> String {
    text_at(d, key).unwrap_or_else(|| fallback.to_string())
}

pub fn int(d: &Obj, key: &str, fallback: i64) -> i64 {
    match d.get(key) {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f.round() as i64)).unwrap_or(fallback),
        Some(Value::Bool(b)) => *b as i64,
        Some(Value::String(s)) => s.trim().parse().unwrap_or(fallback),
        _ => fallback,
    }
}

pub fn is_on(d: &Obj, key: &str) -> bool {
    d.get(key) == Some(&Value::Bool(true))
}

pub fn list<'a>(d: &'a Obj, key: &str) -> &'a [Value] {
    d.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

pub fn texts(d: &Obj, key: &str) -> Vec<String> {
    list(d, key).iter().filter_map(|v| v.as_str().map(str::to_string)).collect()
}

pub fn rows<'a>(d: &'a Obj, key: &str) -> impl Iterator<Item = &'a Obj> {
    list(d, key).iter().filter_map(Value::as_object)
}
