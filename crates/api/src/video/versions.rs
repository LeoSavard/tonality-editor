// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A timeline's versions (module `video-editor`, docs/VIDEO.md, "A timeline's history"), as a photo's edit has
//! them (DESIGN.md §4, "Edit history"): a tree of nodes, the first holding the whole timeline and each other only
//! what differs from its parent, objects recursing and arrays (the storyline) replaced whole. One editing session's
//! saves within three minutes fold into one version, as a photo's checkpoints do. A save made from a version someone
//! else has since moved past is merged as a photo's is ("Merging"): what each side changed since their common
//! ancestor is put together, setting by setting (the name, the size, the rate, the storyline), and when both changed
//! one setting differently the save is kept as its own branch, made current, with the clash said.
//!
//! Generic over JSON: what is versioned is the timeline as JSON, less when it was saved.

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
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Versions {
    pub head: String,
    /// In creation order: a node always comes after its parent.
    pub nodes: Vec<Node>,
}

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
            }],
        }
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    fn node_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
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
        });
        Some(id)
    }

    /// Record `content` as saved from version `base` (the head where `None`) by `session`. `None` where `base`
    /// isn't a version here.
    pub fn save(
        &mut self,
        content: &Value,
        base: Option<&str>,
        session: Option<&str>,
        now: u64,
    ) -> Option<Saved> {
        let base = base.unwrap_or(&self.head).to_string();
        self.node(&base)?;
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
            return self.merge_in(content, &base, session, now);
        }
        let head = self.node(&self.head)?.clone();
        let amend = head.parent.is_some()
            && session.is_some()
            && head.session.as_deref() == session
            && head.label.is_none()
            && head.merged.is_none()
            && !self.has_children(&head.id)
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

    fn merge_in(
        &mut self,
        content: &Value,
        base: &str,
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
        let (their_delta, their_removed) = changes(&before, &theirs_content);
        let (your_delta, your_removed) = changes(&before, content);
        let theirs_set: Vec<String> = touched(&their_delta, &their_removed)
            .iter()
            .map(|p| setting(p).to_string())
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
        clashes.retain(|s| setting_value(&theirs_content, s) != setting_value(content, s));
        if !clashes.is_empty() {
            self.head = yours.clone();
            self.prune();
            return Some(Saved {
                head: self.head.clone(),
                forked: true,
                merged: None,
                conflict: Some(Conflict {
                    settings: clashes
                        .iter()
                        .map(|s| Clash {
                            path: s.clone(),
                            base: setting_value(&before, s),
                            theirs: setting_value(&theirs_content, s),
                            yours: setting_value(content, s),
                        })
                        .collect(),
                    base: ancestor,
                    theirs,
                    yours,
                }),
            });
        }
        let together = apply(&theirs_content, &your_delta, &your_removed);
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
        assert_eq!(v.content_of(&b.head).unwrap(), tl("A", &["x", "y"]));
        assert_eq!(v.content_of(&c.head).unwrap(), tl("A", &["x", "y", "z"]));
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
        assert_eq!(v.content_of(&v.head).unwrap(), tl("Trip", &["x", "y"]));
        // Both changed the storyline: a branch, and the clash.
        let three = v
            .save(&tl("A", &["z"]), Some(&m.from[1]), Some("two"), 3)
            .unwrap();
        assert!(
            three.conflict.is_none(),
            "going on from its own side meets only the rename: {three:?}"
        );
        assert_eq!(v.content_of(&v.head).unwrap(), tl("Trip", &["z"]));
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

    #[test]
    fn an_unchanged_save_from_an_older_version_undoes_nothing() {
        let mut v = Versions::begin(&tl("A", &[]), 0);
        let renamed = v.save(&tl("B", &[]), None, Some("phone"), 1).unwrap();
        let stale = v
            .save(&tl("A", &[]), Some(ORIGINAL), Some("tab"), 2)
            .unwrap();
        assert_eq!(v.head, renamed.head);
        assert_eq!(v.content_of(&v.head).unwrap(), tl("B", &[]));
        assert_eq!(stale.merged.unwrap().node, renamed.head);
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
        assert_eq!(v.checkout(&first).unwrap(), tl("A", &["a"]));
        assert_eq!(v.head, first);
        assert_eq!(
            v.content_of(&last).unwrap(),
            tl("A", &["a", &(MAX_NODES + 19).to_string()])
        );
        assert!(v.save(&tl("B", &[]), Some("nowhere"), None, 0).is_none());
    }
}
