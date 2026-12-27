// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A timeline's versions (module `video-editor`, docs/VIDEO.md, "A timeline's history"), as a photo's edit has
//! them (DESIGN.md §4, "Edit history"): a tree of nodes, the first holding the whole timeline and each other only
//! what differs from its parent, objects recursing and arrays (the storyline) replaced whole. One editing session's
//! saves within three minutes fold into one version, as a photo's checkpoints do. A save made from a version someone
//! else has since moved past is merged as a photo's is ("Merging"): what each side changed since their common
//! ancestor is put together, setting by setting (the name, the size, the rate), and when both changed one setting
//! differently the save is kept as its own branch, made current, with the clash said.
//!
//! The storyline (`items`) and the separated sounds (`audio`) are put together entry by entry, by each entry's `id`:
//! every save gives an id to an entry without one (`with_ids`), so two devices trimming different clips don't clash.
//! Where one of the three sides has an entry without an id (a version saved before ids were kept, a device that
//! doesn't keep them), that list is one setting, replaced whole, as before.
//!
//! Generic over JSON: what is versioned is the timeline as JSON, less when it was saved. One field is read for what it
//! is rather than how it is written: a piece's `grade` (an item's, a lane video's), the same grade written in another
//! form (a device's whole `EditParams`, an identity grade as `{}`) being no change (`grades_as_known`).

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The first version's id.
pub const ORIGINAL: &str = "original";
/// Past this many versions, the least interesting are squashed into their children.
pub const MAX_NODES: usize = 300;
/// How long one session's version goes on absorbing that session's saves.
pub const AMEND_WINDOW_MS: u64 = 180_000;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// A merge's other side: the save it put together with `parent` (ancestry only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged: Option<String>,
    /// Milliseconds since 1970.
    pub created: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// The first version: everything. Any other: what differs from its parent.
    pub delta: Value,
    /// Dotted paths the parent had and this version doesn't.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    /// The first version only, once settings chosen before the first clip went into it: the timeline as it was made,
    /// what another session's save from it was made from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Versions {
    pub head: String,
    /// In creation order: a node always comes after its parent.
    pub nodes: Vec<Node>,
    /// The timeline's exports, oldest first, each on the version it was made from (`Export`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exports: Vec<Export>,
}

/// An export of the timeline, kept with its versions so every device sees it and it outlives a restart: the version
/// it was made from (which is never amended or squashed after, so the film stays what that version is), when, the
/// codec, the frame and its length, and the film: the export's job, whose file waits in the worker's outbox.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Export {
    /// The export's job, which names its film in the worker's outbox.
    pub id: String,
    pub node: String,
    /// Milliseconds since 1970.
    pub created: u64,
    /// `av1` or `hevc`.
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    /// Seconds.
    pub duration: f64,
    /// The film's name.
    pub file: String,
}

/// The most exports a timeline keeps: past it, the oldest go from the list.
pub const MAX_EXPORTS: usize = 50;

/// A save put together with what was saved since its base.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Merged {
    pub node: String,
    /// The head the save found, then the save's own node.
    pub from: [String; 2],
}

/// A save that changed a setting the newer version changed too, differently.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    pub base: String,
    pub theirs: String,
    pub yours: String,
    pub settings: Vec<Clash>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Clash {
    pub path: String,
    pub base: Value,
    pub theirs: Value,
    pub yours: Value,
}

/// What a save did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Saved {
    pub head: String,
    pub forked: bool,
    pub merged: Option<Merged>,
    pub conflict: Option<Conflict>,
}

/// The setting a changed path belongs to: the size is one, and so is the rate; everything else is its own.
fn setting(path: &str) -> &str {
    let top = path.split('.').next().unwrap_or(path);
    match top {
        "width" | "height" => "size",
        "fps_num" | "fps_den" => "rate",
        _ => top,
    }
}

/// The paths of a setting, in the JSON.
fn paths_of(setting: &str) -> Vec<&str> {
    match setting {
        "size" => vec!["width", "height"],
        "rate" => vec!["fps_num", "fps_den"],
        s => vec![s],
    }
}

fn touched(delta: &Value, removed: &[String]) -> Vec<String> {
    fn walk(v: &Value, path: String, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => m.iter().for_each(|(k, v)| {
                walk(
                    v,
                    if path.is_empty() {
                        k.clone()
                    } else {
                        format!("{path}.{k}")
                    },
                    out,
                )
            }),
            _ => out.push(path),
        }
    }
    let mut out = removed.to_vec();
    walk(delta, String::new(), &mut out);
    out
}

fn diff(
    parent: &Value,
    child: &Value,
    path: &str,
    delta: &mut Map<String, Value>,
    removed: &mut Vec<String>,
) {
    let Value::Object(c) = child else { return };
    let dotted = |k: &str| {
        if path.is_empty() {
            k.to_string()
        } else {
            format!("{path}.{k}")
        }
    };
    if let Value::Object(p) = parent {
        removed.extend(p.keys().filter(|k| !c.contains_key(*k)).map(|k| dotted(k)));
    }
    for (k, v) in c {
        let p = parent.get(k).unwrap_or(&Value::Null);
        if p == v {
            continue;
        }
        match (p, v) {
            (_, Value::Null) => removed.push(dotted(k)),
            (Value::Object(_), Value::Object(_)) => {
                let mut sub = Map::new();
                diff(p, v, &dotted(k), &mut sub, removed);
                if !sub.is_empty() {
                    delta.insert(k.clone(), Value::Object(sub));
                }
            }
            _ => {
                delta.insert(k.clone(), v.clone());
            }
        }
    }
}

fn changes(from: &Value, to: &Value) -> (Value, Vec<String>) {
    let (mut delta, mut removed) = (Map::new(), Vec::new());
    diff(from, to, "", &mut delta, &mut removed);
    (Value::Object(delta), removed)
}

fn merge(dst: &mut Value, src: Value) {
    match (dst, src) {
        (Value::Object(d), Value::Object(s)) => {
            for (k, v) in s {
                merge(d.entry(k).or_insert(Value::Null), v);
            }
        }
        (d, s) => *d = s,
    }
}

fn clear(v: &mut Value, dotted: &str) {
    let mut at = v;
    let mut parts = dotted.split('.').peekable();
    while let Some(part) = parts.next() {
        let Some(obj) = at.as_object_mut() else {
            return;
        };
        if parts.peek().is_none() {
            obj.remove(part);
            return;
        }
        let Some(next) = obj.get_mut(part) else {
            return;
        };
        at = next;
    }
}

fn apply(base: &Value, delta: &Value, removed: &[String]) -> Value {
    let mut v = base.clone();
    merge(&mut v, delta.clone());
    for r in removed {
        clear(&mut v, r);
    }
    v
}

fn value_at(v: &Value, dotted: &str) -> Value {
    dotted
        .split('.')
        .try_fold(v, |at, k| at.get(k))
        .cloned()
        .unwrap_or(Value::Null)
}

/// A setting's value: the value itself, or for the size and the rate, its parts together.
fn setting_value(v: &Value, setting: &str) -> Value {
    match paths_of(setting).as_slice() {
        [one] => value_at(v, one),
        many => Value::Object(
            many.iter()
                .map(|p| (p.to_string(), value_at(v, p)))
                .collect(),
        ),
    }
}

fn new_id(seed: &str) -> String {
    use sha2::Digest;
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let s = format!("{seed}:{nanos}:{}", SEQ.fetch_add(1, Ordering::Relaxed));
    hex::encode(&sha2::Sha256::digest(s.as_bytes())[..6])
}

/// The lists put together entry by entry, by each entry's `id`, and whether their order counts: the storyline's
/// does; the separated sounds' and the overlays' don't, each being laid by its `at_s` (and an overlay on its `lane`).
const LISTS: [(&str, bool); 3] = [("items", true), ("audio", false), ("overlays", false)];

/// The longest id kept as given, in bytes (a UUID is 36).
const MAX_ID: usize = 64;

/// An entry's id, where it has one that can be kept: a string of 1 to `MAX_ID` bytes.
fn id_of(entry: &Value) -> Option<&str> {
    entry
        .get("id")?
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= MAX_ID)
}

/// A list of the timeline (`items`, `audio`); absent is empty.
fn list<'a>(content: &'a Value, key: &str) -> &'a [Value] {
    content
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// Whether every entry of a list has an id, none used twice: what putting it together entry by entry needs.
fn identified(entries: &[Value]) -> bool {
    let mut seen = HashSet::new();
    entries
        .iter()
        .all(|e| id_of(e).is_some_and(|id| seen.insert(id)))
}

/// A new entry's id: a random UUID (version 4), as the phone makes them.
fn new_entry_id() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("system randomness");
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = hex::encode(b);
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

/// An entry less its id, to say whether two are the same but for it.
fn without_id(entry: &Value) -> Value {
    let mut e = entry.clone();
    if let Some(o) = e.as_object_mut() {
        o.remove("id");
    }
    e
}

/// A list less its entries' ids.
fn bare(entries: &[Value]) -> Vec<Value> {
    entries.iter().map(without_id).collect()
}

/// `content` with an id on every item and sound. An id given is kept; an entry without one (or with one its list
/// used before it) takes the id of an entry of `known` (the version the save was made from, then the current one) it
/// is the same as but for the id, where that id isn't otherwise used, so a device that doesn't keep ids doesn't
/// change them; any other gets a new one.
fn with_ids(content: &Value, known: &[&Value]) -> Value {
    let mut out = content.clone();
    for (key, _) in LISTS {
        let Some(entries) = out.get_mut(key).and_then(Value::as_array_mut) else {
            continue;
        };
        let mut used: HashSet<String> = HashSet::new();
        let lacking: Vec<usize> = (0..entries.len())
            .filter(|&i| {
                entries[i].is_object()
                    && !id_of(&entries[i]).is_some_and(|id| used.insert(id.to_string()))
            })
            .collect();
        let mut was: Vec<(String, Value)> = Vec::new();
        for e in known.iter().flat_map(|k| list(k, key)) {
            if let Some(id) = id_of(e)
                && !used.contains(id)
                && !was.iter().any(|(w, _)| w == id)
            {
                was.push((id.to_string(), without_id(e)));
            }
        }
        for i in lacking {
            let bare = without_id(&entries[i]);
            let id = match was.iter().position(|(_, e)| *e == bare) {
                Some(at) => was.remove(at).0,
                None => new_entry_id(),
            };
            entries[i]["id"] = Value::String(id);
        }
    }
    out
}

/// The lists whose entries carry a piece's own `grade` (docs/VIDEO.md, "A clip's grade").
const GRADED: [&str; 2] = ["items", "overlays"];

/// Whether two of a piece's grades as written (`None` or `null`: none, its clip's) are the same grade: the same edit
/// as read (`EditParams`), or both as it came (`tonality_video::edit::is_identity_grade`, whatever process version
/// either names; `{}` too). None is only none: an identity grade is a piece's own. One that can't be read is the same
/// only as written.
pub(crate) fn same_grade(a: Option<&Value>, b: Option<&Value>) -> bool {
    use tonality_color::EditParams;
    fn read(v: Option<&Value>) -> Option<Option<EditParams>> {
        match v {
            None | Some(Value::Null) => Some(None),
            Some(g) => serde_json::from_value(g.clone()).ok().map(Some),
        }
    }
    match (read(a), read(b)) {
        (Some(None), Some(None)) => true,
        (Some(Some(x)), Some(Some(y))) => {
            use tonality_video::edit::is_identity_grade;
            x == y || (is_identity_grade(&x) && is_identity_grade(&y))
        }
        _ => a == b,
    }
}

/// `content` with each piece's grade written as a version in `known` (the head, then the version the save was made
/// from) has the same piece's, by its id, where the two are the same grade (`same_grade`): a grade sent again in
/// another form (a device's whole `EditParams` at its process version, its fields in another order or at their
/// defaults written out, an identity grade as `{}`) is then no change, so it makes no version of its own and clashes
/// with nothing, a save crossing the server's own write of the same grade (`timelines::keep_looks`) included.
fn grades_as_known(content: &Value, known: &[&Value]) -> Value {
    let mut out = content.clone();
    for key in GRADED {
        let Some(entries) = out.get_mut(key).and_then(Value::as_array_mut) else {
            continue;
        };
        for entry in entries.iter_mut() {
            let Some(id) = id_of(entry).map(str::to_string) else {
                continue;
            };
            let Some(sent) = entry.get("grade").filter(|g| !g.is_null()).cloned() else {
                continue;
            };
            let kept = known
                .iter()
                .flat_map(|k| list(k, key))
                .filter(|k| id_of(k) == Some(id.as_str()))
                .filter_map(|k| k.get("grade").filter(|g| !g.is_null()))
                .find(|g| same_grade(Some(g), Some(&sent)));
            if let Some(kept) = kept {
                entry["grade"] = kept.clone();
            }
        }
    }
    out
}

/// Whether an entry's field `k` is the same on two sides: a grade as the edit it reads as (`same_grade`), any other
/// as written.
fn same_field(k: &str, a: Option<&Value>, b: Option<&Value>) -> bool {
    if k == "grade" {
        same_grade(a, b)
    } else {
        a == b
    }
}

/// Whether two entries are the same, field by field (`same_field`).
fn same_entry(a: &Value, b: &Value) -> bool {
    match (a.as_object(), b.as_object()) {
        (Some(x), Some(y)) => x
            .keys()
            .chain(y.keys())
            .all(|k| same_field(k, x.get(k), y.get(k))),
        _ => a == b,
    }
}

/// One entry put together from both sides, field by field: each field as the side that changed it has it. `Err`
/// with the fields both changed differently.
fn merge_entry(base: &Value, theirs: &Value, yours: &Value) -> Result<Value, Vec<String>> {
    if same_entry(theirs, base) {
        return Ok(yours.clone());
    }
    if same_entry(yours, base) || same_entry(theirs, yours) {
        return Ok(theirs.clone());
    }
    let empty = Map::new();
    let field = |v: &Value| v.as_object().unwrap_or(&empty).clone();
    let (b, t, y) = (field(base), field(theirs), field(yours));
    let mut keys: Vec<&String> = t.keys().collect();
    keys.extend(y.keys().filter(|k| !t.contains_key(*k)));
    let (mut out, mut clashing) = (Map::new(), Vec::new());
    for k in keys {
        let (bv, tv, yv) = (b.get(k), t.get(k), y.get(k));
        let v = if same_field(k, tv, bv) {
            yv
        } else if same_field(k, yv, bv) || same_field(k, tv, yv) {
            tv
        } else {
            clashing.push(k.clone());
            continue;
        };
        if let Some(v) = v {
            out.insert(k.clone(), v.clone());
        }
    }
    if clashing.is_empty() {
        Ok(Value::Object(out))
    } else {
        Err(clashing)
    }
}

/// A list (`name`, each entry with an id on all three sides) put together entry by entry: an entry one side added
/// is kept, after the entry before it on that side; one removed on one side and left as it was on the other goes;
/// one changed on both is put together field by field. Where `ordered`, the order of the entries all three hold is
/// the side's that changed it. What clashed, by path: `<name>/<id>` (removed on one side, changed on the other),
/// `<name>/<id>/<field>`, `<name>/order`.
fn merge_list(
    name: &str,
    ordered: bool,
    base: &[Value],
    theirs: &[Value],
    yours: &[Value],
) -> (Vec<Value>, Vec<Clash>) {
    fn by_id(l: &[Value]) -> HashMap<&str, &Value> {
        l.iter().filter_map(|e| Some((id_of(e)?, e))).collect()
    }
    fn ids(l: &[Value]) -> Vec<&str> {
        l.iter().filter_map(id_of).collect()
    }
    let (b, t, y) = (by_id(base), by_id(theirs), by_id(yours));
    let (b_ids, t_ids, y_ids) = (ids(base), ids(theirs), ids(yours));
    let mut every: Vec<&str> = Vec::new();
    for id in t_ids.iter().chain(&y_ids).chain(&b_ids) {
        if !every.contains(id) {
            every.push(id);
        }
    }
    let mut clashes = Vec::new();
    let mut kept: HashMap<&str, Value> = HashMap::new();
    let none = Value::Object(Map::new());
    for id in every {
        match (b.get(id).copied(), t.get(id).copied(), y.get(id).copied()) {
            (bv, Some(tv), Some(yv)) => {
                let bv = bv.unwrap_or(&none);
                match merge_entry(bv, tv, yv) {
                    Ok(v) => {
                        kept.insert(id, v);
                    }
                    Err(fields) => clashes.extend(fields.into_iter().map(|f| Clash {
                        path: format!("{name}/{id}/{f}"),
                        base: bv.get(&f).cloned().unwrap_or(Value::Null),
                        theirs: tv.get(&f).cloned().unwrap_or(Value::Null),
                        yours: yv.get(&f).cloned().unwrap_or(Value::Null),
                    })),
                }
            }
            // Removed on one side: gone, unless the other changed it.
            (Some(bv), Some(tv), None) if !same_entry(tv, bv) => clashes.push(Clash {
                path: format!("{name}/{id}"),
                base: bv.clone(),
                theirs: tv.clone(),
                yours: Value::Null,
            }),
            (Some(bv), None, Some(yv)) if !same_entry(yv, bv) => clashes.push(Clash {
                path: format!("{name}/{id}"),
                base: bv.clone(),
                theirs: Value::Null,
                yours: yv.clone(),
            }),
            // Added on one side.
            (None, Some(v), None) | (None, None, Some(v)) => {
                kept.insert(id, v.clone());
            }
            _ => {}
        }
    }
    // The order of what all three hold: the side's that changed it.
    let held = |l: &[&'_ str]| -> Vec<String> {
        l.iter()
            .filter(|id| b.contains_key(*id) && t.contains_key(*id) && y.contains_key(*id))
            .map(|id| id.to_string())
            .collect()
    };
    let (in_b, in_t, in_y) = (held(&b_ids), held(&t_ids), held(&y_ids));
    let order = if !ordered || in_y == in_b || in_t == in_y {
        in_t
    } else if in_t == in_b {
        in_y
    } else {
        clashes.push(Clash {
            path: format!("{name}/order"),
            base: Value::from(b_ids.clone()),
            theirs: Value::from(t_ids.clone()),
            yours: Value::from(y_ids.clone()),
        });
        in_t
    };
    let mut out: Vec<&str> = order
        .iter()
        .filter_map(|id| kept.get_key_value(id.as_str()).map(|(k, _)| *k))
        .collect();
    // What one side added, after the entry before it on that side (and after what theirs added there); where the
    // order means nothing, what this save added goes last.
    let mut added_by_them: HashSet<&str> = HashSet::new();
    for (side, theirs_side) in [(&t_ids, true), (&y_ids, false)] {
        let mut after: Option<&str> = None;
        for &id in side {
            if out.contains(&id) {
                after = Some(id);
                continue;
            }
            if !kept.contains_key(id) {
                continue;
            }
            let mut at = after.map_or(0, |a| {
                out.iter()
                    .position(|o| *o == a)
                    .map_or(out.len(), |p| p + 1)
            });
            if !theirs_side && !ordered {
                at = out.len();
            } else if !theirs_side {
                while at < out.len() && added_by_them.contains(out[at]) {
                    at += 1;
                }
            } else {
                added_by_them.insert(id);
            }
            out.insert(at, id);
            after = Some(id);
        }
    }
    let merged = out.iter().filter_map(|id| kept.remove(id)).collect();
    (merged, clashes)
}

impl Versions {
    /// A history begun from `content`, the timeline as it stands.
    pub fn begin(content: &Value, now: u64) -> Self {
        Versions {
            head: ORIGINAL.into(),
            nodes: vec![Node {
                id: ORIGINAL.into(),
                parent: None,
                merged: None,
                created: now,
                label: None,
                session: None,
                delta: content.clone(),
                removed: Vec::new(),
                made: None,
            }],
            exports: Vec::new(),
        }
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    fn node_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    /// Whether an export was made from version `id`: it stays as it is.
    fn exported(&self, id: &str) -> bool {
        self.exports.iter().any(|e| e.node == id)
    }

    /// An export made from version `e.node` kept, the newest last, `MAX_EXPORTS` at most.
    pub fn add_export(&mut self, e: Export) {
        self.exports.retain(|x| x.id != e.id);
        self.exports.push(e);
        let over = self.exports.len().saturating_sub(MAX_EXPORTS);
        self.exports.drain(..over);
    }

    fn has_children(&self, id: &str) -> bool {
        self.nodes.iter().any(|n| n.parent.as_deref() == Some(id))
    }

    /// The whole timeline a version stands for.
    pub fn content_of(&self, id: &str) -> Option<Value> {
        let mut chain = Vec::new();
        let mut at = Some(id.to_string());
        while let Some(i) = at {
            let n = self.node(&i)?;
            chain.push(n);
            at = n.parent.clone();
            if chain.len() > self.nodes.len() {
                return None;
            }
        }
        Some(chain.iter().rev().fold(Value::Object(Map::new()), |v, n| {
            apply(&v, &n.delta, &n.removed)
        }))
    }

    fn push(
        &mut self,
        parent: &str,
        content: &Value,
        session: Option<&str>,
        now: u64,
    ) -> Option<String> {
        let (delta, removed) = changes(&self.content_of(parent)?, content);
        let id = new_id(parent);
        self.nodes.push(Node {
            id: id.clone(),
            parent: Some(parent.into()),
            merged: None,
            created: now,
            label: None,
            session: session.map(String::from),
            delta,
            removed,
            made: None,
        });
        Some(id)
    }

    /// The first version's settings taken from one session (`Node::made`) made a version of their own, after the
    /// timeline as it was made, where another `session` saves from it.
    fn split_first(&mut self, session: Option<&str>, now: u64) {
        let Some(root) = self.node(ORIGINAL).cloned() else {
            return;
        };
        let (Some(made), Some(by)) = (root.made.clone(), root.session.clone()) else {
            return;
        };
        if session == Some(by.as_str()) {
            return;
        }
        let taken = root.delta.clone();
        let n = self.node_mut(ORIGINAL).expect("the first version");
        (n.delta, n.made, n.session) = (made, None, None);
        if let Some(id) = self.push(ORIGINAL, &taken, Some(&by), now) {
            if self.head == ORIGINAL {
                self.head = id.clone();
            }
            // The first version's children are made from it as it was: they hang from the settings' version.
            for n in self.nodes.iter_mut() {
                if n.parent.as_deref() == Some(ORIGINAL) && n.id != id {
                    n.parent = Some(id.clone());
                }
            }
        }
    }

    /// Record `content` as saved from version `base` (the head where `None`) by `session`, each of its items and
    /// sounds with an id (`with_ids`). `None` where `base` isn't a version here.
    pub fn save(
        &mut self,
        content: &Value,
        base: Option<&str>,
        session: Option<&str>,
        now: u64,
    ) -> Option<Saved> {
        let base = base.unwrap_or(&self.head).to_string();
        // Another session's save from a first version that took one session's settings: made from the timeline as
        // it was made, so those settings become a version of their own first, and the save is put together with
        // them.
        if base == ORIGINAL {
            self.split_first(session, now);
        }
        // The lists sent with an id on every entry: those put together entry by entry where both sides changed them.
        let identified_lists: Vec<&str> = LISTS
            .iter()
            .map(|(key, _)| *key)
            .filter(|key| identified(list(content, key)))
            .collect();
        let (of_base, of_head) = (self.content_of(&base)?, self.content_of(&self.head)?);
        let content = &grades_as_known(
            &with_ids(content, &[&of_base, &of_head]),
            &[&of_head, &of_base],
        );
        let plain = |head: String| Saved {
            head,
            ..Saved::default()
        };
        // The head already is this: a save sent again, or nothing changed.
        if self.content_of(&self.head).as_ref() == Some(content) {
            return Some(plain(self.head.clone()));
        }
        // The same as its base, someone having moved past it: nothing to add, and the head stays (moving it back
        // would undo their save; going back is `checkout`'s). Answered as a merge that brought nothing, so the
        // client takes the head's timeline.
        if self.content_of(&base).as_ref() == Some(content) {
            return Some(Saved {
                merged: Some(Merged {
                    node: self.head.clone(),
                    from: [self.head.clone(), base],
                }),
                ..plain(self.head.clone())
            });
        }
        if base != self.head {
            return self.merge_in(content, &base, &identified_lists, session, now);
        }
        let head = self.node(&self.head)?.clone();
        // Settings chosen before the first clip (the name, the frame, the rate) are the timeline as it was made: they
        // go into the first version, so opening it never brings back a frame chosen against (the phone's rule, the
        // owner's report of 2026-12-16).
        let empty = |c: &Value| LISTS.iter().all(|(key, _)| list(c, key).is_empty());
        // One editing session's only: another session's save from the first version was made from it as it was, and
        // is kept as a version of its own.
        if head.parent.is_none()
            && head.label.is_none()
            && session.is_some()
            && (head.session.is_none() || head.session.as_deref() == session)
            && !self.has_children(&head.id)
            && empty(&self.content_of(&head.id)?)
            && empty(content)
        {
            let n = self.node_mut(&head.id).expect("the head");
            if n.made.is_none() {
                n.made = Some(n.delta.clone());
            }
            (n.delta, n.removed) = (content.clone(), Vec::new());
            n.session = session.map(String::from);
            return Some(plain(head.id));
        }
        let amend = head.parent.is_some()
            && session.is_some()
            && head.session.as_deref() == session
            && head.label.is_none()
            && head.merged.is_none()
            && !self.has_children(&head.id)
            && !self.exported(&head.id)
            && now.saturating_sub(head.created) < AMEND_WINDOW_MS;
        if amend {
            let parent = head.parent.clone().expect("checked");
            let (delta, removed) = changes(&self.content_of(&parent)?, content);
            if delta.as_object().is_some_and(Map::is_empty) && removed.is_empty() {
                self.nodes.retain(|n| n.id != head.id);
                self.head = parent;
            } else {
                let n = self.node_mut(&head.id).expect("the head");
                (n.delta, n.removed) = (delta, removed);
            }
        } else {
            self.head = self.push(&base, content, session, now)?;
        }
        self.prune();
        Some(plain(self.head.clone()))
    }

    fn ancestry(&self, id: &str) -> Vec<String> {
        let mut seen: Vec<String> = Vec::new();
        let mut queue = std::collections::VecDeque::from([id.to_string()]);
        while let Some(at) = queue.pop_front() {
            if seen.contains(&at) {
                continue;
            }
            if let Some(n) = self.node(&at) {
                queue.extend(n.parent.iter().chain(n.merged.iter()).cloned());
                seen.push(at);
            }
        }
        seen
    }

    /// A save from `base`, since moved past, put together with the head. `identified_lists`: the lists the save sent
    /// with an id on every entry.
    fn merge_in(
        &mut self,
        content: &Value,
        base: &str,
        identified_lists: &[&str],
        session: Option<&str>,
        now: u64,
    ) -> Option<Saved> {
        let theirs = self.head.clone();
        let of_base = self.ancestry(base);
        let ancestor = self
            .ancestry(&theirs)
            .into_iter()
            .find(|n| of_base.contains(n))
            .unwrap_or_else(|| ORIGINAL.to_string());
        let before = self.content_of(&ancestor)?;
        let theirs_content = self.content_of(&theirs)?;
        // The lists every side has ids for are put together entry by entry; any other is one setting, in which ids
        // given where there were none are no change.
        let by_entry: Vec<(&str, bool)> = LISTS
            .into_iter()
            .filter(|(key, _)| {
                identified_lists.contains(key)
                    && identified(list(&before, key))
                    && identified(list(&theirs_content, key))
            })
            .collect();
        let whole: Vec<&str> = LISTS
            .iter()
            .map(|(key, _)| *key)
            .filter(|key| !by_entry.iter().any(|(k, _)| k == key))
            .collect();
        let ids_only = |a: &Value, b: &Value| -> Vec<String> {
            whole
                .iter()
                .filter(|key| {
                    list(a, key) != list(b, key) && bare(list(a, key)) == bare(list(b, key))
                })
                .map(|key| key.to_string())
                .collect()
        };
        let (their_delta, their_removed) = changes(&before, &theirs_content);
        let (mut your_delta, mut your_removed) = changes(&before, content);
        let their_ids_only = ids_only(&before, &theirs_content);
        for key in ids_only(&before, content) {
            if let Some(d) = your_delta.as_object_mut() {
                d.remove(&key);
            }
            your_removed.retain(|r| *r != key);
        }
        let theirs_set: Vec<String> = touched(&their_delta, &their_removed)
            .iter()
            .map(|p| setting(p).to_string())
            .filter(|s| !their_ids_only.contains(s))
            .collect();
        let yours = self.push(base, content, session, now)?;
        if theirs_set.is_empty() {
            self.head = yours;
            self.prune();
            return Some(Saved {
                head: self.head.clone(),
                ..Saved::default()
            });
        }
        let mut clashes: Vec<String> = touched(&your_delta, &your_removed)
            .iter()
            .map(|p| setting(p).to_string())
            .filter(|s| theirs_set.contains(s))
            .collect();
        clashes.sort();
        clashes.dedup();
        let both_changed: Vec<(&str, bool)> = by_entry
            .into_iter()
            .filter(|(key, _)| clashes.iter().any(|s| s == key))
            .collect();
        clashes.retain(|s| !both_changed.iter().any(|(key, _)| s == key));
        clashes.retain(|s| {
            if whole.contains(&s.as_str()) {
                bare(list(&theirs_content, s)) != bare(list(content, s))
            } else {
                setting_value(&theirs_content, s) != setting_value(content, s)
            }
        });
        let mut settings: Vec<Clash> = clashes
            .iter()
            .map(|s| Clash {
                path: s.clone(),
                base: setting_value(&before, s),
                theirs: setting_value(&theirs_content, s),
                yours: setting_value(content, s),
            })
            .collect();
        let mut lists = Vec::new();
        for (key, ordered) in both_changed {
            let (merged, clashed) = merge_list(
                key,
                ordered,
                list(&before, key),
                list(&theirs_content, key),
                list(content, key),
            );
            settings.extend(clashed);
            lists.push((key, merged));
        }
        if !settings.is_empty() {
            self.head = yours.clone();
            self.prune();
            return Some(Saved {
                head: self.head.clone(),
                forked: true,
                merged: None,
                conflict: Some(Conflict {
                    settings,
                    base: ancestor,
                    theirs,
                    yours,
                }),
            });
        }
        let mut together = apply(&theirs_content, &your_delta, &your_removed);
        if let Some(t) = together.as_object_mut() {
            for (key, merged) in lists {
                // A list neither side writes when empty (the sounds) stays unwritten.
                if merged.is_empty()
                    && !(theirs_content.get(key).is_some() && content.get(key).is_some())
                {
                    t.remove(key);
                } else {
                    t.insert(key.to_string(), Value::Array(merged));
                }
            }
        }
        let node = if together == theirs_content {
            theirs.clone()
        } else {
            let node = self.push(&theirs, &together, session, now)?;
            self.node_mut(&node).expect("just pushed").merged = Some(yours.clone());
            node
        };
        self.head = node.clone();
        self.prune();
        Some(Saved {
            head: self.head.clone(),
            forked: false,
            merged: Some(Merged {
                node,
                from: [theirs, yours],
            }),
            conflict: None,
        })
    }

    /// Make version `id` current, and return the timeline it is.
    pub fn checkout(&mut self, id: &str) -> Option<Value> {
        let v = self.content_of(id)?;
        self.head = id.to_string();
        Some(v)
    }

    /// Delete every version after `id`, on every branch (its descendants: a merge goes where its `parent` does, its
    /// other side being ancestry only), named ones too, make `id` current, and return the timeline it is. Only
    /// descendants go: every other version is kept as what differs from its parent, so removing one with anything
    /// after it would change what those mean. A merge kept whose other side went no longer names it. `None` where
    /// `id` isn't a version here.
    pub fn delete_after(&mut self, id: &str) -> Option<Value> {
        let v = self.content_of(id)?;
        let mut gone: HashSet<String> = HashSet::new();
        let mut inside: HashSet<&str> = HashSet::from([id]);
        // A node always comes after its parent, so one pass finds every descendant.
        for n in &self.nodes {
            if n.parent.as_deref().is_some_and(|p| inside.contains(p)) {
                inside.insert(&n.id);
                gone.insert(n.id.clone());
            }
        }
        self.nodes.retain(|n| !gone.contains(&n.id));
        // The exports of the versions gone go from the list with them.
        self.exports.retain(|e| !gone.contains(&e.node));
        for n in &mut self.nodes {
            if n.merged.as_ref().is_some_and(|m| gone.contains(m)) {
                n.merged = None;
            }
        }
        self.head = id.to_string();
        Some(v)
    }

    pub fn set_label(&mut self, id: &str, label: Option<String>) -> bool {
        let Some(n) = self.node_mut(id) else {
            return false;
        };
        n.label = label
            .map(|l| l.trim().chars().take(80).collect::<String>())
            .filter(|l| !l.is_empty());
        true
    }

    /// Past `MAX_NODES`, squash the oldest version that carries nothing of its own worth keeping (not the first, the
    /// head, a named one, a fork point or a merge's other side) into its only child.
    fn prune(&mut self) {
        while self.nodes.len() > MAX_NODES {
            let squashable = self.nodes.iter().position(|n| {
                n.parent.is_some()
                    && n.id != self.head
                    && n.label.is_none()
                    && !self.exported(&n.id)
                    && !self
                        .nodes
                        .iter()
                        .any(|m| m.merged.as_deref() == Some(n.id.as_str()))
                    && self
                        .nodes
                        .iter()
                        .filter(|c| c.parent.as_deref() == Some(n.id.as_str()))
                        .count()
                        == 1
            });
            let Some(i) = squashable else { return };
            let gone_id = self.nodes[i].id.clone();
            let child = self
                .nodes
                .iter()
                .position(|c| c.parent.as_deref() == Some(gone_id.as_str()))
                .expect("counted");
            let child_id = self.nodes[child].id.clone();
            let (Some(full), Some(parent)) =
                (self.content_of(&child_id), self.nodes[i].parent.clone())
            else {
                return;
            };
            let Some(parent_content) = self.content_of(&parent) else {
                return;
            };
            let (delta, removed) = changes(&parent_content, &full);
            let c = &mut self.nodes[child];
            (c.parent, c.delta, c.removed) = (Some(parent), delta, removed);
            self.nodes.remove(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tl(name: &str, items: &[&str]) -> Value {
        json!({ "id": "t", "name": name, "width": 3840, "height": 2160, "fps_num": 60, "fps_den": 1,
            "items": items.iter().map(|k| json!({ "key": k, "in_s": 0.0, "out_s": 1.0 })).collect::<Vec<_>>() })
    }

    /// A timeline less the ids its items and sounds were given.
    fn plain(mut v: Value) -> Value {
        for key in ["items", "audio"] {
            if let Some(l) = v.get_mut(key).and_then(Value::as_array_mut) {
                l.iter_mut().filter_map(Value::as_object_mut).for_each(|e| {
                    e.remove("id");
                });
            }
        }
        v
    }

    #[test]
    fn settings_before_the_first_clip_are_the_first_version() {
        let mut v = Versions::begin(&tl("A", &[]), 0);
        let mut upright = tl("Trip", &[]);
        upright["width"] = 1080.into();
        let s = v.save(&upright, None, Some("tab"), 1_000).unwrap();
        assert_eq!(
            (s.head.as_str(), v.nodes.len()),
            (ORIGINAL, 1),
            "no step of its own"
        );
        assert_eq!(plain(v.content_of(ORIGINAL).unwrap()), upright);
        // The first clip is a version after it; opening the first brings back the frame chosen, adding nothing.
        let mut with = tl("Trip", &["x"]);
        with["width"] = 1080.into();
        let c = v.save(&with, None, Some("tab"), 2_000).unwrap();
        assert_ne!(c.head, ORIGINAL);
        assert_eq!(plain(v.checkout(ORIGINAL).unwrap())["width"], 1080);
        assert_eq!(v.nodes.len(), 2);
    }

    #[test]
    fn saves_fold_by_session_and_versions_rebuild() {
        let mut v = Versions::begin(&tl("A", &[]), 0);
        let a = v.save(&tl("A", &["x"]), None, Some("tab"), 1_000).unwrap();
        let b = v
            .save(&tl("A", &["x", "y"]), Some(&a.head), Some("tab"), 2_000)
            .unwrap();
        assert_eq!(
            a.head, b.head,
            "one session's saves within the window are one version"
        );
        assert_eq!(v.nodes.len(), 2);
        let c = v
            .save(
                &tl("A", &["x", "y", "z"]),
                Some(&b.head),
                Some("tab"),
                2_000 + AMEND_WINDOW_MS,
            )
            .unwrap();
        assert_ne!(c.head, b.head, "past the window, a new version");
        assert_eq!(plain(v.content_of(&b.head).unwrap()), tl("A", &["x", "y"]));
        assert_eq!(
            plain(v.content_of(&c.head).unwrap()),
            tl("A", &["x", "y", "z"])
        );
        // Undone back to where the version began: it goes.
        let d = v.save(
            &tl("A", &["x", "y"]),
            Some(&c.head),
            Some("tab"),
            2_001 + AMEND_WINDOW_MS,
        );
        assert_eq!(d.unwrap().head, b.head);
        // Sent again: nothing new.
        let n = v.nodes.len();
        v.save(
            &tl("A", &["x", "y"]),
            Some(ORIGINAL),
            Some("other"),
            9_999_999,
        )
        .unwrap();
        assert_eq!(v.nodes.len(), n);
    }

    #[test]
    fn a_stale_save_merges_or_says_what_clashed() {
        let mut v = Versions::begin(&tl("A", &["x"]), 0);
        // Renamed in one tab, cut in another: both.
        let one = v.save(&tl("Trip", &["x"]), None, Some("one"), 1).unwrap();
        let two = v
            .save(&tl("A", &["x", "y"]), Some(ORIGINAL), Some("two"), 2)
            .unwrap();
        let m = two.merged.expect("merged");
        assert_eq!(m.from[0], one.head);
        assert_eq!(
            plain(v.content_of(&v.head).unwrap()),
            tl("Trip", &["x", "y"])
        );
        // Both changed the storyline: a branch, and the clash.
        let three = v
            .save(&tl("A", &["z"]), Some(&m.from[1]), Some("two"), 3)
            .unwrap();
        assert!(
            three.conflict.is_none(),
            "going on from its own side meets only the rename: {three:?}"
        );
        assert_eq!(plain(v.content_of(&v.head).unwrap()), tl("Trip", &["z"]));
        let head = v.head.clone();
        let four = v
            .save(&tl("Trip", &["w"]), Some(ORIGINAL), Some("three"), 4)
            .unwrap();
        assert!(four.forked);
        let c = four.conflict.unwrap();
        assert_eq!(c.theirs, head);
        assert_eq!(c.settings.len(), 1);
        assert_eq!(c.settings[0].path, "items");
        assert_eq!(v.head, c.yours);
        // The size is one setting.
        let mut v = Versions::begin(&tl("A", &[]), 0);
        let mut wide = tl("A", &[]);
        wide["width"] = json!(1920);
        let mut tall = tl("A", &[]);
        tall["height"] = json!(1080);
        v.save(&wide, None, Some("one"), 1).unwrap();
        let s = v.save(&tall, Some(ORIGINAL), Some("two"), 2).unwrap();
        let c = s.conflict.unwrap();
        assert_eq!(c.settings[0].path, "size");
        assert_eq!(
            c.settings[0].theirs,
            json!({ "width": 1920, "height": 2160 })
        );
    }

    /// A timeline whose items have ids: each `(id, key, in, out)`.
    fn cut(items: &[(&str, &str, f64, f64)]) -> Value {
        let mut t = tl("A", &[]);
        t["items"] = items
            .iter()
            .map(|(id, k, i, o)| json!({ "id": id, "key": k, "in_s": i, "out_s": o }))
            .collect();
        t
    }

    fn abc() -> Value {
        cut(&[
            ("a", "k1", 0.0, 1.0),
            ("b", "k2", 0.0, 1.0),
            ("c", "k3", 0.0, 1.0),
        ])
    }

    fn ids(v: &Value) -> Vec<&str> {
        list(v, "items").iter().filter_map(id_of).collect()
    }

    #[test]
    fn two_trims_of_different_clips_merge() {
        let mut v = Versions::begin(&abc(), 0);
        let one = v
            .save(
                &cut(&[
                    ("a", "k1", 0.5, 1.0),
                    ("b", "k2", 0.0, 1.0),
                    ("c", "k3", 0.0, 1.0),
                ]),
                None,
                Some("phone"),
                1,
            )
            .unwrap();
        let two = v
            .save(
                &cut(&[
                    ("a", "k1", 0.0, 1.0),
                    ("b", "k2", 0.0, 0.8),
                    ("c", "k3", 0.0, 1.0),
                ]),
                Some(ORIGINAL),
                Some("tab"),
                2,
            )
            .unwrap();
        assert!(two.conflict.is_none(), "{two:?}");
        assert_eq!(two.merged.unwrap().from[0], one.head);
        assert_eq!(
            v.content_of(&v.head).unwrap(),
            cut(&[
                ("a", "k1", 0.5, 1.0),
                ("b", "k2", 0.0, 0.8),
                ("c", "k3", 0.0, 1.0)
            ])
        );
        // One clip, its in point on one side and its out point on the other: both.
        let head = v.head.clone();
        v.save(
            &cut(&[
                ("a", "k1", 0.25, 1.0),
                ("b", "k2", 0.0, 0.8),
                ("c", "k3", 0.0, 1.0),
            ]),
            None,
            Some("phone"),
            3,
        )
        .unwrap();
        let s = v
            .save(
                &cut(&[
                    ("a", "k1", 0.5, 0.75),
                    ("b", "k2", 0.0, 0.8),
                    ("c", "k3", 0.0, 1.0),
                ]),
                Some(&head),
                Some("tab"),
                4,
            )
            .unwrap();
        assert!(s.conflict.is_none(), "{s:?}");
        assert_eq!(
            list(&v.content_of(&v.head).unwrap(), "items")[0],
            json!({ "id": "a", "key": "k1", "in_s": 0.25, "out_s": 0.75 })
        );
    }

    #[test]
    fn one_field_changed_on_both_sides_clashes() {
        let mut v = Versions::begin(&abc(), 0);
        let mut graded = abc();
        graded["items"][2]["grade"] = json!({ "exposure": 0.5 });
        graded["items"][0]["in_s"] = json!(0.5);
        let one = v.save(&graded, None, Some("phone"), 1).unwrap();
        let mut other = abc();
        other["items"][0]["in_s"] = json!(0.25);
        other["items"][1]["sound_apart"] = json!(true);
        let s = v.save(&other, Some(ORIGINAL), Some("tab"), 2).unwrap();
        assert!(s.forked);
        let c = s.conflict.unwrap();
        assert_eq!(c.theirs, one.head);
        assert_eq!(
            c.settings,
            [Clash {
                path: "items/a/in_s".into(),
                base: json!(0.0),
                theirs: json!(0.5),
                yours: json!(0.25)
            }]
        );
        assert_eq!(v.head, c.yours, "the save is its own branch, current");
        assert_eq!(
            v.content_of(&v.head).unwrap(),
            other,
            "as it was sent, nothing of the other side's"
        );
    }

    #[test]
    fn removed_on_one_side_and_trimmed_on_the_other_clashes() {
        let mut v = Versions::begin(&abc(), 0);
        let without_b = cut(&[("a", "k1", 0.0, 1.0), ("c", "k3", 0.0, 1.0)]);
        v.save(&without_b, None, Some("phone"), 1).unwrap();
        let b_trimmed = cut(&[
            ("a", "k1", 0.0, 1.0),
            ("b", "k2", 0.5, 1.0),
            ("c", "k3", 0.0, 1.0),
        ]);
        let s = v.save(&b_trimmed, Some(ORIGINAL), Some("tab"), 2).unwrap();
        let c = s.conflict.unwrap();
        assert_eq!(c.settings.len(), 1);
        assert_eq!(c.settings[0].path, "items/b");
        assert_eq!(c.settings[0].theirs, Value::Null);
        assert_eq!(c.settings[0].yours["in_s"], 0.5);
        // Removed on one side, another trimmed on the other: it goes, the trim stays.
        let mut v = Versions::begin(&abc(), 0);
        v.save(&without_b, None, Some("phone"), 1).unwrap();
        let a_trimmed = cut(&[
            ("a", "k1", 0.5, 1.0),
            ("b", "k2", 0.0, 1.0),
            ("c", "k3", 0.0, 1.0),
        ]);
        let s = v.save(&a_trimmed, Some(ORIGINAL), Some("tab"), 2).unwrap();
        assert!(s.conflict.is_none());
        assert_eq!(
            v.content_of(&v.head).unwrap(),
            cut(&[("a", "k1", 0.5, 1.0), ("c", "k3", 0.0, 1.0)])
        );
    }

    #[test]
    fn an_insert_on_one_side_and_a_reorder_on_the_other_merge() {
        let mut v = Versions::begin(&abc(), 0);
        let inserted = cut(&[
            ("a", "k1", 0.0, 1.0),
            ("x", "k9", 0.0, 2.0),
            ("b", "k2", 0.0, 1.0),
            ("c", "k3", 0.0, 1.0),
        ]);
        v.save(&inserted, None, Some("phone"), 1).unwrap();
        let reordered = cut(&[
            ("c", "k3", 0.0, 1.0),
            ("a", "k1", 0.0, 1.0),
            ("b", "k2", 0.0, 1.0),
        ]);
        let s = v.save(&reordered, Some(ORIGINAL), Some("tab"), 2).unwrap();
        assert!(s.conflict.is_none(), "{s:?}");
        assert_eq!(ids(&v.content_of(&v.head).unwrap()), ["c", "a", "x", "b"]);
        // Both added after the same clip: theirs first, then this save's.
        let head = v.head.clone();
        let mut more = v.content_of(&head).unwrap();
        more["items"].as_array_mut().unwrap().insert(
            1,
            json!({ "id": "y", "key": "k8", "in_s": 0.0, "out_s": 1.0 }),
        );
        v.save(&more, None, Some("phone"), 3).unwrap();
        let mut mine = v.content_of(&head).unwrap();
        mine["items"].as_array_mut().unwrap().insert(
            1,
            json!({ "id": "z", "key": "k7", "in_s": 0.0, "out_s": 1.0 }),
        );
        v.save(&mine, Some(&head), Some("tab"), 4).unwrap();
        assert_eq!(
            ids(&v.content_of(&v.head).unwrap()),
            ["c", "y", "z", "a", "x", "b"]
        );
        // Both reordered, differently: the order clashes, said by ids.
        let mut v = Versions::begin(&abc(), 0);
        v.save(
            &cut(&[
                ("b", "k2", 0.0, 1.0),
                ("a", "k1", 0.0, 1.0),
                ("c", "k3", 0.0, 1.0),
            ]),
            None,
            Some("phone"),
            1,
        )
        .unwrap();
        let s = v.save(&reordered, Some(ORIGINAL), Some("tab"), 2).unwrap();
        let c = s.conflict.unwrap();
        assert_eq!(c.settings.len(), 1);
        assert_eq!(c.settings[0].path, "items/order");
        assert_eq!(
            (
                &c.settings[0].base,
                &c.settings[0].theirs,
                &c.settings[0].yours
            ),
            (
                &json!(["a", "b", "c"]),
                &json!(["b", "a", "c"]),
                &json!(["c", "a", "b"])
            )
        );
    }

    #[test]
    fn overlays_merge_by_id_as_sounds_do() {
        let laid = |overlays: &[(&str, f64, u32)]| {
            let mut t = abc();
            t["overlays"] = overlays
                .iter()
                .map(|(id, at, lane)| {
                    json!({ "id": id, "kind": "video", "key": "k1", "in_s": 0.0, "out_s": 1.0, "at_s": at, "lane": lane })
                })
                .collect();
            t
        };
        let mut v = Versions::begin(&laid(&[("o1", 0.0, 0), ("o2", 1.0, 0)]), 0);
        // One device moves an overlay up a lane; another moves the other one in time: both.
        v.save(
            &laid(&[("o1", 0.0, 1), ("o2", 1.0, 0)]),
            None,
            Some("phone"),
            1,
        )
        .unwrap();
        let s = v
            .save(
                &laid(&[("o1", 0.0, 0), ("o2", 1.5, 0)]),
                Some(ORIGINAL),
                Some("tab"),
                2,
            )
            .unwrap();
        assert!(s.conflict.is_none(), "{s:?}");
        assert_eq!(
            v.content_of(&v.head).unwrap(),
            laid(&[("o1", 0.0, 1), ("o2", 1.5, 0)])
        );
        // The same one moved in time on both: a clash named by the overlay.
        let head = v.head.clone();
        v.save(
            &laid(&[("o1", 0.5, 1), ("o2", 1.5, 0)]),
            None,
            Some("phone"),
            3,
        )
        .unwrap();
        let s = v
            .save(
                &laid(&[("o1", 0.25, 1), ("o2", 1.5, 0)]),
                Some(&head),
                Some("tab"),
                4,
            )
            .unwrap();
        let c = s.conflict.unwrap();
        assert_eq!(c.settings[0].path, "overlays/o1/at_s");
    }

    /// A piece's grade the server wrote (`timelines::keep_looks`, its own serialisation) and the same grade a phone's
    /// save sends in its own form (its whole `EditParams`, defaults written out, from the version before the
    /// server's), and an identity grade against `{}`: the same, so no clash and, with nothing else changed, no new
    /// version; with something else changed, put together (PEER S-73).
    #[test]
    fn a_grade_in_another_form_is_no_change() {
        let mut g = tonality_color::EditParams::default();
        g.exposure.ev = 0.6;
        g.saturation = -20.0;
        let server = serde_json::to_value(&g).unwrap();
        // The phone's: every field it has written out, defaults included, its keys in its own order.
        let mut phone = serde_json::Map::new();
        for (k, v) in server.as_object().unwrap().iter().rev() {
            phone.insert(k.clone(), v.clone());
        }
        for (k, v) in [
            ("vibrance", json!(0.0)),
            ("haze", json!(0.0)),
            ("masks", json!([])),
            ("spots", json!([])),
        ] {
            phone.insert(k.into(), v);
        }
        let phone = Value::Object(phone);
        assert_ne!(phone, server, "written differently");
        assert!(same_grade(Some(&phone), Some(&server)), "read the same");
        let identity = serde_json::to_value(tonality_color::EditParams::default()).unwrap();
        assert!(
            same_grade(Some(&json!({})), Some(&identity)),
            "identity is `{{}}`"
        );
        assert!(
            !same_grade(None, Some(&json!({}))),
            "none is not as it came"
        );
        assert!(!same_grade(
            Some(&json!({ "exposure": { "ev": 0.5 } })),
            Some(&server)
        ));

        let graded = |item: Option<&Value>, over: Option<&Value>, out: f64| {
            let mut t = cut(&[("a", "k1", 0.0, 1.0), ("b", "k1", 0.0, out)]);
            t["overlays"] = json!([{ "id": "o", "kind": "video", "key": "k1", "in_s": 0.0, "out_s": 1.0, "at_s": 0.0, "lane": 0 }]);
            if let Some(g) = item {
                t["items"][0]["grade"] = g.clone();
            }
            if let Some(g) = over {
                t["overlays"][0]["grade"] = g.clone();
            }
            t
        };
        let mut v = Versions::begin(&graded(None, None, 1.0), 0);
        let before = v.head.clone();
        // The server gives both pieces the old grade, a version of its own.
        let s = v
            .save(&graded(Some(&server), Some(&server), 1.0), None, None, 1)
            .unwrap();
        let written = s.head.clone();
        let count = v.nodes.len();
        // The phone wrote the same first, from the version before: the same timeline, nothing new.
        let s = v
            .save(
                &graded(Some(&phone), Some(&phone), 1.0),
                Some(&before),
                Some("phone"),
                2,
            )
            .unwrap();
        assert!(s.conflict.is_none() && !s.forked, "{s:?}");
        assert_eq!(
            (v.head.clone(), v.nodes.len()),
            (written.clone(), count),
            "no version of its own"
        );
        // Sent again from the head in its own form: still nothing new.
        let s = v
            .save(
                &graded(Some(&phone), Some(&phone), 1.0),
                None,
                Some("phone"),
                3,
            )
            .unwrap();
        assert_eq!((s.head, v.nodes.len()), (written.clone(), count));
        // With a trim besides, from the version before: put together, the grade as kept, the trim the phone's.
        let s = v
            .save(
                &graded(Some(&phone), Some(&phone), 0.5),
                Some(&before),
                Some("phone"),
                4,
            )
            .unwrap();
        assert!(s.conflict.is_none() && s.merged.is_some(), "{s:?}");
        let now = v.content_of(&v.head).unwrap();
        assert_eq!(
            (&now["items"][0]["grade"], &now["overlays"][0]["grade"]),
            (&server, &server)
        );
        assert_eq!(now["items"][1]["out_s"], 0.5);

        // An identity grade the server wrote, and the phone's `{}` crossing it: the same.
        let mut v = Versions::begin(&graded(None, None, 1.0), 0);
        let before = v.head.clone();
        let written = v
            .save(
                &graded(Some(&identity), Some(&identity), 1.0),
                None,
                None,
                1,
            )
            .unwrap()
            .head;
        let count = v.nodes.len();
        let s = v
            .save(
                &graded(
                    Some(&json!({})),
                    Some(&json!({ "processVersion": 12 })),
                    1.0,
                ),
                Some(&before),
                Some("phone"),
                2,
            )
            .unwrap();
        assert!(s.conflict.is_none(), "{s:?}");
        assert_eq!(
            (v.head.clone(), v.nodes.len()),
            (written, count),
            "identity is `{{}}`: no change"
        );
        // A grade really changed on both sides still clashes.
        let s = v
            .save(
                &graded(Some(&json!({ "exposure": { "ev": 1.0 } })), None, 1.0),
                Some(&before),
                Some("tab"),
                3,
            )
            .unwrap();
        let c = s
            .conflict
            .expect("a grade changed differently on both sides");
        assert_eq!(c.settings[0].path, "items/a/grade");
    }

    #[test]
    fn a_sounds_owner_is_kept_through_a_save_and_a_merge() {
        // The phone's `owner` (tonalite-ios PEER.md P-9): the id of the clip a sound was separated from, kept as it
        // came and merged as any other field of the sound.
        let with = |owner: Option<&str>, at: f64| {
            let mut t = abc();
            let mut sound =
                json!({ "id": "s1", "key": "k1", "in_s": 0.0, "out_s": 1.0, "at_s": at });
            if let Some(o) = owner {
                sound["owner"] = json!(o);
            }
            t["audio"] = json!([sound]);
            t
        };
        let mut v = Versions::begin(&with(None, 0.0), 0);
        v.save(&with(Some("item-2"), 0.0), None, Some("phone"), 1)
            .unwrap();
        let s = v
            .save(&with(None, 0.5), Some(ORIGINAL), Some("tab"), 2)
            .unwrap();
        assert!(s.conflict.is_none(), "{s:?}");
        assert_eq!(v.content_of(&v.head).unwrap(), with(Some("item-2"), 0.5));
    }

    #[test]
    fn sounds_merge_by_id_in_any_order() {
        let laid = |sounds: &[(&str, f64)]| {
            let mut t = abc();
            t["audio"] = sounds
                .iter()
                .map(|(id, at)| json!({ "id": id, "key": "k1", "in_s": 0.0, "out_s": 1.0, "at_s": at }))
                .collect();
            t
        };
        let mut v = Versions::begin(&laid(&[("s1", 0.0), ("s2", 1.0)]), 0);
        v.save(&laid(&[("s2", 1.0), ("s1", 0.5)]), None, Some("phone"), 1)
            .unwrap();
        let s = v
            .save(
                &laid(&[("s1", 0.0), ("s2", 1.0), ("s3", 2.0)]),
                Some(ORIGINAL),
                Some("tab"),
                2,
            )
            .unwrap();
        assert!(s.conflict.is_none(), "{s:?}");
        assert_eq!(
            v.content_of(&v.head).unwrap(),
            laid(&[("s2", 1.0), ("s1", 0.5), ("s3", 2.0)])
        );
        let head = v.head.clone();
        v.save(
            &laid(&[("s2", 1.0), ("s1", 0.75), ("s3", 2.0)]),
            None,
            Some("phone"),
            3,
        )
        .unwrap();
        let s = v
            .save(
                &laid(&[("s1", 0.25), ("s2", 1.0), ("s3", 2.0)]),
                Some(&head),
                Some("tab"),
                4,
            )
            .unwrap();
        assert_eq!(s.conflict.unwrap().settings[0].path, "audio/s1/at_s");
    }

    #[test]
    fn a_save_gives_ids_to_items_without_and_keeps_them() {
        let mut v = Versions::begin(&tl("A", &["x"]), 0);
        let s = v.save(&tl("A", &["x", "y"]), None, Some("tab"), 1).unwrap();
        let kept = v.content_of(&s.head).unwrap();
        let given = ids(&kept);
        assert_eq!(given.len(), 2);
        assert!(
            given
                .iter()
                .all(|id| id.len() == 36 && id.as_bytes()[14] == b'4'),
            "{given:?}"
        );
        assert_ne!(given[0], given[1]);
        // Sent again by a device that doesn't keep ids: the same version, the same ids.
        let n = v.nodes.len();
        let again = v
            .save(&tl("A", &["x", "y"]), None, Some("phone"), 2)
            .unwrap();
        assert_eq!((again.head, v.nodes.len()), (s.head.clone(), n));
        // An id given is kept; one used twice is given a new one the second time; one without takes the id of the
        // item of its base it is the same as.
        let mut sent = kept.clone();
        sent["items"][1]["in_s"] = json!(0.5);
        sent["items"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "id": given[1], "key": "z", "in_s": 0.0, "out_s": 1.0 }));
        sent["items"][0].as_object_mut().unwrap().remove("id");
        let after = with_ids(&sent, &[&kept]);
        let now = ids(&after);
        assert_eq!(
            now[0], given[0],
            "the same as its base's first, whose id nobody else uses"
        );
        assert_eq!(now[1], given[1]);
        assert!(now[2] != given[0] && now[2] != given[1]);
    }

    #[test]
    fn without_ids_the_storyline_is_one_setting() {
        // Saved before ids were kept: the first version's items have none.
        let mut v = Versions::begin(&tl("A", &["x", "y"]), 0);
        let mut one = tl("A", &["x", "y"]);
        one["items"][0]["in_s"] = json!(0.5);
        v.save(&one, None, Some("phone"), 1).unwrap();
        let mut two = tl("A", &["x", "y"]);
        two["items"][1]["out_s"] = json!(0.5);
        let s = v.save(&two, Some(ORIGINAL), Some("tab"), 2).unwrap();
        let c = s.conflict.unwrap();
        assert_eq!(c.settings.len(), 1);
        assert_eq!(c.settings[0].path, "items");
        // From then on the versions have ids; a save sent without them is still the whole storyline.
        let mut v = Versions::begin(&abc(), 0);
        v.save(
            &cut(&[
                ("a", "k1", 0.5, 1.0),
                ("b", "k2", 0.0, 1.0),
                ("c", "k3", 0.0, 1.0),
            ]),
            None,
            Some("phone"),
            1,
        )
        .unwrap();
        let mut bare = abc();
        bare["items"][1]["out_s"] = json!(0.5);
        bare["items"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .for_each(|i| {
                i.as_object_mut().unwrap().remove("id");
            });
        let s = v.save(&bare, Some(ORIGINAL), Some("tab"), 2).unwrap();
        assert_eq!(s.conflict.unwrap().settings[0].path, "items");
    }

    #[test]
    fn an_unchanged_save_from_an_older_version_undoes_nothing() {
        let mut v = Versions::begin(&tl("A", &[]), 0);
        let renamed = v.save(&tl("B", &[]), None, Some("phone"), 1).unwrap();
        let stale = v
            .save(&tl("A", &[]), Some(ORIGINAL), Some("tab"), 2)
            .unwrap();
        // The rename went into the first version (nothing in the timeline yet); the tab's save, made from the
        // timeline as it was made, takes it out into a version of its own, which stays current.
        assert_eq!(renamed.head, ORIGINAL);
        assert_ne!(v.head, ORIGINAL);
        assert_eq!(v.content_of(&v.head).unwrap(), tl("B", &[]));
        assert_eq!(v.content_of(ORIGINAL).unwrap(), tl("A", &[]));
        assert_eq!(stale.merged.unwrap().node, v.head);
    }

    #[test]
    fn checkout_and_pruning_keep_what_matters() {
        let mut v = Versions::begin(&tl("A", &[]), 0);
        let first = v.save(&tl("A", &["a"]), None, None, 1).unwrap().head;
        assert!(v.set_label(&first, Some("  Rough cut ".into())));
        for i in 0..(MAX_NODES + 20) {
            v.save(&tl("A", &["a", &i.to_string()]), None, None, 10 + i as u64)
                .unwrap();
        }
        assert!(v.nodes.len() <= MAX_NODES);
        assert_eq!(v.node(&first).unwrap().label.as_deref(), Some("Rough cut"));
        let last = v.head.clone();
        assert_eq!(plain(v.checkout(&first).unwrap()), tl("A", &["a"]));
        assert_eq!(v.head, first);
        assert_eq!(
            plain(v.content_of(&last).unwrap()),
            tl("A", &["a", &(MAX_NODES + 19).to_string()])
        );
        assert!(v.save(&tl("B", &[]), Some("nowhere"), None, 0).is_none());
    }

    /// Everything after a version goes, on every branch, named versions too, and it is current; a merge goes with
    /// its `parent`, not its other side.
    #[test]
    fn deleting_after_a_version_takes_its_descendants() {
        let mut v = Versions::begin(&tl("A", &["x"]), 0);
        // Renamed in one tab; cut from the first version in another, put together with the rename.
        let one = v
            .save(&tl("Trip", &["x"]), None, Some("one"), 1)
            .unwrap()
            .head;
        let two = v
            .save(&tl("A", &["x", "y"]), Some(ORIGINAL), Some("two"), 2)
            .unwrap();
        let m = two.merged.expect("merged");
        let yours = m.from[1].clone();
        assert_eq!(
            v.node(&m.node).unwrap().parent.as_deref(),
            Some(one.as_str())
        );
        // Then on from the merge, named.
        let after = v
            .save(&tl("Trip", &["x", "y", "z"]), None, Some("two"), 3)
            .unwrap()
            .head;
        assert!(v.set_label(&after, Some("Cut 2".into())));
        let n = v.nodes.len();

        // After the cut's own side: nothing comes from it, the merge's parent being the rename.
        let mut w = v.clone();
        assert_eq!(plain(w.delete_after(&yours).unwrap()), tl("A", &["x", "y"]));
        assert_eq!((w.head.as_str(), w.nodes.len()), (yours.as_str(), n));
        assert_eq!(
            w.node(&m.node).unwrap().merged.as_deref(),
            Some(yours.as_str())
        );

        // After the rename: the merge and what came after it go, the name with them; the cut's side stays.
        let mut w = v.clone();
        assert_eq!(plain(w.delete_after(&one).unwrap()), tl("Trip", &["x"]));
        assert_eq!(w.head, one);
        let left: Vec<&str> = w.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(left, [ORIGINAL, one.as_str(), yours.as_str()]);
        assert!(w.nodes.iter().all(|n| n.label.is_none()));
        assert_eq!(plain(w.content_of(&yours).unwrap()), tl("A", &["x", "y"]));
        // A save goes on from it.
        let next = w
            .save(&tl("Trip", &["q"]), None, Some("one"), 9_999_999)
            .unwrap();
        assert_eq!(
            w.node(&next.head).unwrap().parent.as_deref(),
            Some(one.as_str())
        );

        // After the last version: nothing to delete, and it is current.
        let mut w = v.clone();
        w.checkout(ORIGINAL);
        assert_eq!(
            plain(w.delete_after(&after).unwrap()),
            tl("Trip", &["x", "y", "z"])
        );
        assert_eq!((w.head.as_str(), w.nodes.len()), (after.as_str(), n));

        // After the first: everything else.
        let mut w = v.clone();
        assert_eq!(plain(w.delete_after(ORIGINAL).unwrap()), tl("A", &["x"]));
        assert_eq!((w.head.as_str(), w.nodes.len()), (ORIGINAL, 1));

        // Not a version here: nothing changes.
        let mut w = v.clone();
        assert!(w.delete_after("nowhere").is_none());
        assert_eq!(w, v);

        // A merge kept whose other side went: it stays as it was, and no longer names it.
        let mut v = Versions::begin(&tl("A", &["x"]), 0);
        let cut = v
            .save(&tl("A", &["x", "y"]), None, Some("one"), 1)
            .unwrap()
            .head;
        v.checkout(ORIGINAL);
        let one = v
            .save(&tl("Trip", &["x"]), None, Some("two"), 2)
            .unwrap()
            .head;
        let m = v
            .save(&tl("A", &["x", "y", "z"]), Some(&cut), Some("one"), 3)
            .unwrap()
            .merged
            .expect("merged");
        assert_eq!(m.from[0], one);
        let before = v.content_of(&m.node).unwrap();
        assert_eq!(plain(before.clone()), tl("Trip", &["x", "y", "z"]));
        v.delete_after(&cut).unwrap();
        assert!(v.node(&m.from[1]).is_none());
        let kept = v.node(&m.node).unwrap();
        assert_eq!(
            (kept.parent.as_deref(), kept.merged.as_deref()),
            (Some(one.as_str()), None)
        );
        assert_eq!(v.content_of(&m.node).unwrap(), before);
    }

    fn export(id: &str, node: &str) -> Export {
        Export {
            id: id.into(),
            node: node.into(),
            created: 0,
            codec: "av1".into(),
            width: 1920,
            height: 1080,
            fps: 30.0,
            duration: 26.0,
            file: "Trip.mp4".into(),
        }
    }

    /// A version exported from stays as it was: the session's next save is a version of its own rather than amending
    /// it; deleting the versions after one takes their exports from the list; the list keeps the newest.
    #[test]
    fn a_version_exported_from_is_kept_as_it_was() {
        let mut v = Versions::begin(&tl("A", &[]), 0);
        let a = v.save(&tl("A", &["x"]), None, Some("tab"), 1_000).unwrap();
        v.add_export(export("e1", &a.head));
        let b = v
            .save(&tl("A", &["x", "y"]), None, Some("tab"), 2_000)
            .unwrap();
        assert_ne!(a.head, b.head, "not amended: the export's version stays");
        assert_eq!(
            v.content_of(&a.head).unwrap()["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        v.add_export(export("e2", &b.head));
        let back = serde_json::from_value::<Versions>(serde_json::to_value(&v).unwrap()).unwrap();
        assert_eq!(back.exports, v.exports, "kept with the versions");
        v.delete_after(&a.head);
        assert_eq!(
            v.exports.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            ["e1"]
        );
        for i in 0..MAX_EXPORTS + 5 {
            v.add_export(export(&format!("n{i}"), &a.head));
        }
        assert_eq!(v.exports.len(), MAX_EXPORTS);
        assert_eq!(
            v.exports.last().unwrap().id,
            format!("n{}", MAX_EXPORTS + 4)
        );
        // A record from before exports were kept reads with none.
        let old: Versions =
            serde_json::from_value(json!({ "head": "original", "nodes": [] })).unwrap();
        assert!(old.exports.is_empty());
    }
}
