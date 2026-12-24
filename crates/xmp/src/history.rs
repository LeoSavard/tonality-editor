// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Edit history: every saved edit is a node in a tree kept inside `sc:Sidecar`, so it travels with the photo.
//!
//! The root is the untouched original, holding the complete default parameters it was created with; every
//! other node holds only what differs from its parent. Saving from an older node starts a branch instead of
//! discarding what came after it. A device that saves from a node someone else has since moved past is merged,
//! as git merges: what each side changed since their common ancestor is put together, and when both changed the
//! same setting to different values the save forks instead and the clash is handed back to be chosen. `head` is the node `sc:Edit` currently holds — `sc:Edit` stays the full, current edit, so
//! anything that reads only it (an older Tonalité, an export) is unaffected. See DESIGN.md §4, "Edit history".

use crate::{SidecarDoc, SidecarError, etag_of, merge, utc_now};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tonality_color::params::EditParams;

/// The root's id. There is one root, and it is always the original.
pub const ORIGINAL: &str = "original";

/// Past this many nodes, the least interesting ones are squashed into their children (see `prune`).
pub const MAX_NODES: usize = 300;

/// How long one autosaved node keeps absorbing further autosaves from the same editing session. Past it, the
/// next checkpoint starts a new node, so an afternoon's editing leaves a trail rather than a single step.
pub const AMEND_WINDOW_S: i64 = 180;

/// Leaf paths a delta sets, plus the ones it clears: `exposure.ev`, `mixer.orange.saturation`, `tone.curve`.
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

/// The setting a changed path belongs to, as the editor presents it: Temperature, Tint and the as-shot switch
/// are one white balance; the lens strengths are one lens correction; crop, straighten and keystone are one
/// geometry; defringe's amounts and hue bands are one defringe, and a LUT with its amount and space one LUT. Everything else is its own control.
fn setting(path: &str) -> &str {
    ["whiteBalance", "lens", "geometry", "defringe", "lut"]
        .into_iter()
        .find(|group| {
            path.strip_prefix(group)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        })
        .unwrap_or(path)
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum NodeKind {
    /// The untouched original.
    Original,
    /// The edit a sidecar already held when history began.
    Imported,
    /// A save the person asked for (Save, leaving the page, exporting).
    Save,
    /// A checkpoint taken after a pause in editing; folds further checkpoints in until sealed.
    Auto,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// `etag_of` this node's full edit: what exports record, and what a client edits from.
    pub etag: String,
    pub created: String,
    pub kind: NodeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Who saved it: the user's name in a Tonalité that had sign-in. The core, for one person, leaves it empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// The editor tab that saved it, so its own checkpoints fold together and another device's never do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// Where it was saved from: `device:<id>` for a paired device's save, `web` for the browser's. Metadata as
    /// `session` is: nothing merges, forks or amends by it. Nodes saved before it was kept have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// The root: the complete edit. Any other node: only the fields that differ from its parent.
    pub delta: Value,
    /// Dotted paths the parent had and this node clears (an optional field turned off). XMP has no null, so
    /// a removal can't live in `delta`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    /// A merge's other side: the save it put together with `parent`. Only ancestry reads it; the delta is
    /// against `parent` alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct History {
    pub head: String,
    /// In creation order: a node always comes after its parent.
    pub nodes: Vec<Node>,
    /// Virtual copies: further entries for the same photo, each with a head of its own in this one tree.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub copies: Vec<VirtualCopy>,
}

/// A virtual copy (DESIGN.md §15, "Virtual copies"): a second look at the same photo, kept in the photo's own
/// sidecar as another head of its history. It starts at any version, saves move only its own head, and its
/// versions are nodes like any other, so the tree shows where it branched.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VirtualCopy {
    /// `c` and six hex digits: part of the copy's key, `<asset key>~<id>`.
    pub id: String,
    pub name: String,
    pub head: String,
}

/// What `SidecarDoc::commit` is asked to record.
pub struct Commit<'a> {
    pub edit: &'a EditParams,
    /// The node the client edited from. When it isn't the head, the save forks.
    pub base: &'a str,
    /// A pause-triggered checkpoint rather than a save the person asked for.
    pub checkpoint: bool,
    pub session: Option<&'a str>,
    pub user: Option<&'a str>,
    /// Where the save came from, recorded as each node it creates' `by`: `device:<id>` or `web`.
    pub by: Option<&'a str>,
    /// The conflicting save this one settles: the node a conflict answered as `yours`. Sent with `base` set to
    /// the conflict's `theirs`, the save goes on top of it as the person chose, without merging again.
    pub resolves: Option<&'a str>,
}

/// What `delete_after` took away, so it can be said.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Deleted {
    /// How many versions went.
    pub nodes: usize,
    /// Virtual copies whose head was among them.
    pub copies: Vec<VirtualCopy>,
    /// The names of the snapshots (labelled versions) among them.
    pub labels: Vec<String>,
    /// The photo's own head was among them, and moved to the node (only when deleting from a virtual copy).
    pub photo_moved: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Committed {
    pub head: String,
    /// The save branched off a node that was no longer the head: someone else saved in between, and changed a
    /// setting this save changed too. Nothing was lost; both are in the tree, and `conflict` says what clashed.
    pub forked: bool,
    /// Someone else saved in between and the two were put together: `head` is the merge.
    pub merged: Option<Merged>,
    pub conflict: Option<Conflict>,
}

/// A save made from an older version, put together with what was saved since.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Merged {
    /// The node the edit now is.
    pub node: String,
    /// What it put together: the head the save found, then the save's own node.
    pub from: [String; 2],
}

/// A save made from an older version that changed a setting the newer one also changed, differently. The save
/// is kept as its own branch and is the head; the person picks, and saves the result with `resolves`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    /// The common ancestor both changed from.
    pub base: String,
    /// The head the save found.
    pub theirs: String,
    /// The save's own node.
    pub yours: String,
    pub settings: Vec<Clash>,
}

/// One setting both sides changed to different values. A value is `null` where the setting is at its default.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Clash {
    /// As `setting` names it: `whiteBalance`, `exposure.ev`, `mixer.orange.saturation`.
    pub path: String,
    pub base: Value,
    pub theirs: Value,
    pub yours: Value,
}

/// The value at a dotted path, `null` when it isn't there (left out at its default).
fn value_at(v: &Value, dotted: &str) -> Value {
    dotted
        .split('.')
        .try_fold(v, |at, k| at.get(k))
        .cloned()
        .unwrap_or(Value::Null)
}

/// Does a change at `a` touch a change at `b`: the same path, or one inside the other.
fn overlaps(a: &str, b: &str) -> bool {
    let inside = |long: &str, short: &str| {
        long.strip_prefix(short)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    };
    inside(a, b) || inside(b, a)
}

fn canonical(edit: &EditParams) -> Value {
    serde_json::to_value(edit).expect("edit params serialize")
}

/// Fields of `child` that differ from `parent`, recursing into objects; arrays and scalars are replaced whole.
/// A field `child` doesn't have — left out at its default, as saturation 0 or no geometry is — is removed.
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
        let here = dotted(k);
        match (p, v) {
            (_, Value::Null) => removed.push(here),
            (Value::Object(_), Value::Object(_)) => {
                let mut sub = Map::new();
                diff(p, v, &here, &mut sub, removed);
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

fn clear(v: &mut Value, dotted: &str) {
    let mut at = v;
    let mut parts = dotted.split('.').peekable();
    while let Some(part) = parts.next() {
        let Some(obj) = at.as_object_mut() else {
            return;
        };
        // Removed, not set to null: a field left out at its default reads back as that default, and null
        // isn't a number. (Histories written before this held only fields that read null as none.)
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

/// `YYYY-MM-DDTHH:MM:SSZ`, as `utc_now` writes it → Unix seconds.
fn unix_of(stamp: &str) -> Option<i64> {
    let n: Vec<i64> = stamp
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().ok())
        .collect::<Option<_>>()?;
    let [year, month, day, hour, minute, second] = <[i64; 6]>::try_from(n.get(..6)?).ok()?;
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468;
    Some(days * 86400 + hour * 3600 + minute * 60 + second)
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// A short id, unique within one photo's history.
fn new_id(parent: &str, etag: &str) -> String {
    use sha2::Digest;
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seed = format!(
        "{parent}:{etag}:{nanos}:{}:{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    );
    hex::encode(&sha2::Sha256::digest(seed.as_bytes())[..6])
}

/// The id of the edit a sidecar held before it had a history: a function of that edit alone.
fn imported_id(etag: &str) -> String {
    use sha2::Digest;
    hex::encode(&sha2::Sha256::digest(format!("imported:{etag}").as_bytes())[..6])
}

impl History {
    /// A new history: the original, and — when the sidecar already holds an edit — that edit as its child.
    pub fn begin(current: &EditParams) -> Self {
        let original = EditParams::default();
        let root = Node {
            id: ORIGINAL.into(),
            parent: None,
            etag: etag_of(&original),
            created: utc_now(),
            kind: NodeKind::Original,
            label: None,
            user: None,
            session: None,
            by: None,
            delta: canonical(&original),
            removed: Vec::new(),
            merged: None,
        };
        let mut h = History {
            head: ORIGINAL.into(),
            nodes: vec![root],
            copies: Vec::new(),
        };
        if etag_of(current) != h.nodes[0].etag {
            h.push(ORIGINAL, current, NodeKind::Imported, None, None, None)
                .expect("the root exists");
            // Until the first save stores it, this history is rebuilt on every read, so the node's id must come
            // out the same each time: the editor sends it back as the base of its save, and a random id would
            // be gone by then ("this photo's history has no version …" on every photo edited before 0.3.0).
            let stable = imported_id(&h.nodes[1].etag);
            h.nodes[1].id = stable.clone();
            h.head = stable;
        }
        h
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn copy(&self, id: &str) -> Option<&VirtualCopy> {
        self.copies.iter().find(|c| c.id == id)
    }

    /// A new virtual copy named `name`, starting at version `from`.
    pub fn add_copy(&mut self, name: &str, from: &str) -> Result<VirtualCopy> {
        if self.node(from).is_none() {
            bail!(SidecarError::UnknownVersion { id: from.into() });
        }
        let mut id = format!("c{}", &new_id(from, name)[..6]);
        while self.copy(&id).is_some() {
            id = format!("c{}", &new_id(&id, name)[..6]);
        }
        let c = VirtualCopy {
            id,
            name: name.trim().to_string(),
            head: from.into(),
        };
        self.copies.push(c.clone());
        Ok(c)
    }

    pub fn rename_copy(&mut self, id: &str, name: &str) -> Result<()> {
        let c = self
            .copies
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| SidecarError::UnknownCopy { id: id.into() })?;
        c.name = name.trim().to_string();
        Ok(())
    }

    /// Take a virtual copy away. Its versions stay in the tree, as any branch's do.
    pub fn remove_copy(&mut self, id: &str) -> Result<()> {
        let before = self.copies.len();
        self.copies.retain(|c| c.id != id);
        if self.copies.len() == before {
            bail!(SidecarError::UnknownCopy { id: id.into() });
        }
        Ok(())
    }

    /// Run `f` with `copy`'s head as the head — or as it is, for `None` — and keep where `f` leaves it as that
    /// copy's head. The photo's own head waits in the copy's place meanwhile, so every head is in the history
    /// while `f` runs and pruning keeps them all.
    pub fn with_copy<R>(
        &mut self,
        copy: Option<&str>,
        f: impl FnOnce(&mut History) -> Result<R>,
    ) -> Result<R> {
        let Some(id) = copy else { return f(self) };
        let i = self
            .copies
            .iter()
            .position(|c| c.id == id)
            .ok_or_else(|| SidecarError::UnknownCopy { id: id.into() })?;
        std::mem::swap(&mut self.head, &mut self.copies[i].head);
        let r = f(self);
        std::mem::swap(&mut self.head, &mut self.copies[i].head);
        r
    }

    fn node_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    fn has_children(&self, id: &str) -> bool {
        self.nodes.iter().any(|n| n.parent.as_deref() == Some(id))
    }

    /// A version as the editor should see it: `edit_of`, rendered as this build renders (the core has one
    /// rendering, `PROCESS_VERSION`, and no older ones to pin a version to). This is what `GET …/history` lists
    /// and what a checkout makes current. The original is the absence of an edit: today's defaults.
    pub fn version_of(&self, id: &str) -> Result<EditParams> {
        if id == ORIGINAL {
            return Ok(EditParams::default());
        }
        // Under the process version it was saved under, as `SidecarDoc::edit`.
        self.edit_of(id)
    }

    /// The full edit a node stands for, rebuilt from the root down its ancestry, exactly as stored. Deltas are
    /// taken against this, so it is handed back as written. Anything handed out goes through `version_of`.
    pub fn edit_of(&self, id: &str) -> Result<EditParams> {
        let mut chain = Vec::new();
        let mut at = Some(id.to_string());
        while let Some(i) = at {
            let n = self
                .node(&i)
                .ok_or_else(|| SidecarError::UnknownVersion { id: i.clone() })?;
            chain.push(n);
            at = n.parent.clone();
            if chain.len() > self.nodes.len() {
                bail!("the edit history has a cycle at {id}");
            }
        }
        let mut full = Value::Object(Map::new());
        for n in chain.iter().rev() {
            merge(&mut full, n.delta.clone());
            for r in &n.removed {
                clear(&mut full, r);
            }
        }
        serde_json::from_value(full).context("rebuilding an edit from the history")
    }

    /// Append a node for `edit` under `parent`, storing only what differs from it.
    fn push(
        &mut self,
        parent: &str,
        edit: &EditParams,
        kind: NodeKind,
        session: Option<&str>,
        user: Option<&str>,
        by: Option<&str>,
    ) -> Result<String> {
        let (delta, removed) = self.delta_from(parent, edit)?;
        let etag = etag_of(edit);
        let id = new_id(parent, &etag);
        self.nodes.push(Node {
            id: id.clone(),
            parent: Some(parent.into()),
            etag,
            created: utc_now(),
            kind,
            label: None,
            user: user.map(String::from),
            session: session.map(String::from),
            by: by.map(String::from),
            delta,
            removed,
            merged: None,
        });
        Ok(id)
    }

    fn delta_from(&self, parent: &str, edit: &EditParams) -> Result<(Value, Vec<String>)> {
        let base = canonical(&self.edit_of(parent)?);
        let (mut delta, mut removed) = (Map::new(), Vec::new());
        diff(&base, &canonical(edit), "", &mut delta, &mut removed);
        Ok((Value::Object(delta), removed))
    }

    /// Record `c` against this history. `exported` are the ETags exports were made from: a node an export
    /// came from is never rewritten or squashed, so the version history keeps pointing at what was exported.
    pub fn commit(&mut self, c: &Commit, exported: &[String]) -> Result<Committed> {
        if self.node(c.base).is_none() {
            bail!(SidecarError::UnknownVersion { id: c.base.into() });
        }
        let etag = etag_of(c.edit);
        let kind = if c.checkpoint {
            NodeKind::Auto
        } else {
            NodeKind::Save
        };
        let plain = |head: String| Committed {
            head,
            forked: false,
            merged: None,
            conflict: None,
        };

        // The person's choice after a conflict, made on top of `theirs`, while their own branch is still the head.
        if let Some(yours) = c.resolves.filter(|y| *y == self.head && *y != c.base) {
            let yours = yours.to_string();
            let node = self.push(c.base, c.edit, NodeKind::Save, c.session, c.user, c.by)?;
            self.node_mut(&node).expect("just pushed").merged = Some(yours.clone());
            self.head = node.clone();
            self.prune(exported);
            return Ok(Committed {
                merged: Some(Merged {
                    node,
                    from: [c.base.to_string(), yours],
                }),
                ..plain(self.head.clone())
            });
        }

        // Nothing changed since the base. From the head: a save the person asked for seals the checkpoint it would
        // otherwise have amended. From an older version someone has since moved past: nothing to add, and the head
        // stays (moving it back would undo their save; going back is `checkout`'s). The answer is a merge that
        // brought nothing, so the client takes the head's edit.
        if self.node(c.base).is_some_and(|b| b.etag == etag) {
            if c.base != self.head {
                return Ok(Committed {
                    merged: Some(Merged {
                        node: self.head.clone(),
                        from: [self.head.clone(), c.base.to_string()],
                    }),
                    ..plain(self.head.clone())
                });
            }
            if !c.checkpoint && self.amendable(c, exported) {
                self.node_mut(c.base).expect("checked").kind = NodeKind::Save;
            }
            return Ok(plain(self.head.clone()));
        }

        // The head already is this edit: a save sent again (a retry after a dropped answer, a resolve resent).
        // Nothing is added; the answer is the one the first time gave, as far as it can be told.
        if c.base != self.head && self.node(&self.head).is_some_and(|h| h.etag == etag) {
            let head = self.node(&self.head).expect("checked");
            let merged = match (&head.merged, &head.parent) {
                (Some(other), Some(parent)) => Some(Merged {
                    node: head.id.clone(),
                    from: [parent.clone(), other.clone()],
                }),
                _ => None,
            };
            return Ok(Committed {
                merged,
                ..plain(self.head.clone())
            });
        }

        if c.base != self.head {
            return self.merge_in(c, kind, exported);
        }

        if self.amendable(c, exported) && self.same_controls(c)? {
            let parent = self
                .node(c.base)
                .and_then(|n| n.parent.clone())
                .expect("an amendable node has a parent");
            let (delta, removed) = self.delta_from(&parent, c.edit)?;
            if delta.as_object().is_some_and(Map::is_empty) && removed.is_empty() {
                // Undone back to where the step began: the step goes, rather than staying as "no changes".
                self.nodes.retain(|n| n.id != c.base);
                self.head = parent;
                return Ok(plain(self.head.clone()));
            }
            let n = self.node_mut(c.base).expect("checked");
            (n.delta, n.removed, n.etag, n.kind) = (delta, removed, etag, kind);
            // The same session's checkpoint, so the same place; kept to the latest save's word all the same.
            if let Some(by) = c.by {
                n.by = Some(by.to_string());
            }
        } else {
            self.head = self.push(c.base, c.edit, kind, c.session, c.user, c.by)?;
        }
        self.prune(exported);
        Ok(plain(self.head.clone()))
    }

    /// Every node `id` comes from, itself included, through merges' other sides too.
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

    /// The nearest node both `a` and `b` come from. There is always one: the original.
    fn common_ancestor(&self, a: &str, b: &str) -> String {
        let of_a = self.ancestry(a);
        self.ancestry(b)
            .into_iter()
            .find(|n| of_a.contains(n))
            .unwrap_or_else(|| ORIGINAL.to_string())
    }

    /// A save from `c.base`, which someone else has moved past: put the two together. What each side changed
    /// since their common ancestor is taken; a setting both changed to different values is a clash, and then
    /// nothing is put together — the save is kept as its own branch, made the head, and the clashes go back.
    fn merge_in(&mut self, c: &Commit, kind: NodeKind, exported: &[String]) -> Result<Committed> {
        let theirs = self.head.clone();
        let ancestor = self.common_ancestor(c.base, &theirs);
        let before = canonical(&self.edit_of(&ancestor)?);
        let (theirs_edit, yours_edit) = (canonical(&self.edit_of(&theirs)?), canonical(c.edit));
        let changes = |to: &Value| {
            let (mut delta, mut removed) = (Map::new(), Vec::new());
            diff(&before, to, "", &mut delta, &mut removed);
            (Value::Object(delta), removed)
        };
        let (their_delta, their_removed) = changes(&theirs_edit);
        let (your_delta, your_removed) = changes(&yours_edit);
        let theirs_touched: Vec<String> = touched(&their_delta, &their_removed)
            .iter()
            .map(|p| setting(p).to_string())
            .collect();

        let yours = self.push(c.base, c.edit, kind, c.session, c.user, c.by)?;
        // Nothing happened on their side since the save's base (the head went back to an older version, say):
        // the save simply goes on.
        if theirs_touched.is_empty() {
            self.head = yours;
            self.prune(exported);
            return Ok(Committed {
                head: self.head.clone(),
                forked: false,
                merged: None,
                conflict: None,
            });
        }

        let mut clashes: Vec<String> = Vec::new();
        for y in touched(&your_delta, &your_removed) {
            let y = setting(&y);
            for t in theirs_touched.iter().filter(|t| overlaps(t, y)) {
                let at = if t.len() <= y.len() { t.as_str() } else { y };
                if !clashes.iter().any(|c| c == at) {
                    clashes.push(at.to_string());
                }
            }
        }
        // Both set it to the same thing: no clash.
        clashes.retain(|p| value_at(&theirs_edit, p) != value_at(&yours_edit, p));
        // A clash inside another is said once, as the outer one.
        let outer: Vec<String> = clashes
            .iter()
            .filter(|p| {
                !clashes
                    .iter()
                    .any(|q| q != *p && overlaps(q, p) && q.len() < p.len())
            })
            .cloned()
            .collect();

        if !outer.is_empty() {
            self.head = yours.clone();
            self.prune(exported);
            return Ok(Committed {
                head: self.head.clone(),
                forked: true,
                merged: None,
                conflict: Some(Conflict {
                    settings: outer
                        .iter()
                        .map(|p| Clash {
                            path: p.clone(),
                            base: value_at(&before, p),
                            theirs: value_at(&theirs_edit, p),
                            yours: value_at(&yours_edit, p),
                        })
                        .collect(),
                    base: ancestor,
                    theirs,
                    yours,
                }),
            });
        }

        let mut together = theirs_edit;
        merge(&mut together, your_delta);
        for r in &your_removed {
            clear(&mut together, r);
        }
        let together: EditParams =
            serde_json::from_value(together).context("putting two saves together")?;
        // Everything the save changed, the head already had: it stays where it is.
        let node = if etag_of(&together) == self.node(&theirs).expect("the head").etag {
            theirs.clone()
        } else {
            let node = self.push(&theirs, &together, NodeKind::Save, c.session, c.user, c.by)?;
            self.node_mut(&node).expect("just pushed").merged = Some(yours.clone());
            node
        };
        self.head = node.clone();
        self.prune(exported);
        Ok(Committed {
            head: self.head.clone(),
            forked: false,
            merged: Some(Merged {
                node,
                from: [theirs, yours],
            }),
            conflict: None,
        })
    }

    /// Can this save fold into the head instead of adding a node? Only this session's own recent,
    /// unlabelled, unexported checkpoint that nothing has branched from.
    fn amendable(&self, c: &Commit, exported: &[String]) -> bool {
        let Some(head) = self.node(&self.head) else {
            return false;
        };
        head.id == c.base
            && head.kind == NodeKind::Auto
            && c.session.is_some()
            && head.session.as_deref() == c.session
            && head.label.is_none()
            && !exported.contains(&head.etag)
            && !self.has_children(&head.id)
            && unix_of(&head.created).is_some_and(|t| now_unix() - t < AMEND_WINDOW_S)
    }

    /// Does this save go on adjusting a setting the head checkpoint already adjusted? Then it belongs to that
    /// step, with whatever else changed in the same pause: white balance tweaked three times, with exposure
    /// nudged in between, is one step. A save that only touches settings the step never did starts the next
    /// one, so the history still reads the way the photo was edited. (Requiring *only* the head's controls
    /// split every tweak that came with anything else into a step of its own.)
    fn same_controls(&self, c: &Commit) -> Result<bool> {
        let head = self.node(&self.head).expect("amendable checked it");
        let (delta, removed) = self.delta_from(&head.id, c.edit)?;
        let before = touched(&head.delta, &head.removed);
        let before: Vec<&str> = before.iter().map(|p| setting(p)).collect();
        Ok(touched(&delta, &removed)
            .iter()
            .any(|p| before.contains(&setting(p))))
    }

    /// Move the head to `id`, and return the edit it holds.
    pub fn checkout(&mut self, id: &str) -> Result<EditParams> {
        let edit = self.version_of(id)?;
        self.head = id.to_string();
        Ok(edit)
    }

    /// Every node after `id` — its descendants, on every branch — in creation order. Not `id` itself.
    pub fn after(&self, id: &str) -> Vec<&Node> {
        let mut inside = std::collections::HashSet::from([id]);
        let mut out = Vec::new();
        // A node always comes after its parent, so one pass finds the whole subtree.
        for n in &self.nodes {
            if n.parent.as_deref().is_some_and(|p| inside.contains(p)) {
                inside.insert(n.id.as_str());
                out.push(n);
            }
        }
        out
    }

    /// Delete everything after `id` and make `id` current for `copy` (the photo itself for `None`). Only
    /// descendants go: every other node is stored as a difference from its parent, so removing a node with
    /// anything after it would change what those mean. Another head among the deleted moves to `id` when it is
    /// the photo's own, and takes its virtual copy with it otherwise. What exports recorded is not touched.
    pub fn delete_after(&mut self, copy: Option<&str>, id: &str) -> Result<Deleted> {
        if self.node(id).is_none() {
            bail!(SidecarError::UnknownVersion { id: id.into() });
        }
        if let Some(c) = copy.filter(|c| self.copy(c).is_none()) {
            bail!(SidecarError::UnknownCopy { id: c.into() });
        }
        let gone: std::collections::HashSet<String> =
            self.after(id).into_iter().map(|n| n.id.clone()).collect();
        let mut deleted = Deleted {
            nodes: gone.len(),
            labels: self
                .nodes
                .iter()
                .filter(|n| gone.contains(&n.id))
                .filter_map(|n| n.label.clone())
                .collect(),
            ..Deleted::default()
        };
        match copy {
            None => self.head = id.to_string(),
            Some(_) if gone.contains(&self.head) => {
                self.head = id.to_string();
                deleted.photo_moved = true;
            }
            Some(_) => {}
        }
        let (kept, removed) = std::mem::take(&mut self.copies)
            .into_iter()
            .map(|mut c| {
                if copy == Some(c.id.as_str()) {
                    c.head = id.to_string();
                }
                c
            })
            .partition(|c| !gone.contains(&c.head));
        (self.copies, deleted.copies) = (kept, removed);
        self.nodes.retain(|n| !gone.contains(&n.id));
        Ok(deleted)
    }

    pub fn set_label(&mut self, id: &str, label: Option<String>) -> Result<()> {
        let n = self
            .node_mut(id)
            .ok_or_else(|| SidecarError::UnknownVersion { id: id.into() })?;
        n.label = label
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty());
        Ok(())
    }

    /// Past `MAX_NODES`, squash the oldest node that carries nothing of its own worth keeping — not the
    /// original, the head, a label, an export, or a fork point — into its only child.
    fn prune(&mut self, exported: &[String]) {
        while self.nodes.len() > MAX_NODES {
            let squashable = self.nodes.iter().position(|n| {
                n.kind != NodeKind::Original
                    && n.id != self.head
                    && !self.copies.iter().any(|c| c.head == n.id)
                    && !self
                        .nodes
                        .iter()
                        .any(|m| m.merged.as_deref() == Some(n.id.as_str()))
                    && n.label.is_none()
                    && !exported.contains(&n.etag)
                    && self
                        .nodes
                        .iter()
                        .filter(|c| c.parent.as_deref() == Some(n.id.as_str()))
                        .count()
                        == 1
            });
            let Some(i) = squashable else { return };
            let gone = self.nodes.remove(i);
            let parent = gone
                .parent
                .clone()
                .expect("only the original has no parent");
            let child = self
                .nodes
                .iter()
                .position(|c| c.parent.as_deref() == Some(gone.id.as_str()))
                .expect("counted above");
            let Ok(edit) = self.edit_of_through(&self.nodes[child].id, &gone) else {
                return;
            };
            let Ok((delta, removed)) = self.delta_from(&parent, &edit) else {
                return;
            };
            let c = &mut self.nodes[child];
            (c.parent, c.delta, c.removed) = (Some(parent), delta, removed);
        }
    }

    /// `edit_of` for a node whose parent was just removed from `nodes` as `gone`.
    fn edit_of_through(&self, id: &str, gone: &Node) -> Result<EditParams> {
        let mut with = self.clone();
        with.nodes.push(gone.clone());
        with.edit_of(id)
    }
}

impl SidecarDoc {
    /// This photo's history — begun from the current edit when the sidecar predates history.
    pub fn history(&self) -> History {
        self.sidecar
            .get("history")
            .cloned()
            .and_then(|v| serde_json::from_value::<History>(v).ok())
            .filter(|h| h.node(&h.head).is_some())
            .unwrap_or_else(|| History::begin(&self.edit()))
    }

    /// The version the photo — or its virtual copy `copy` — is at, when it has been edited: its history's head
    /// as stored. `None` for one never edited (the head the original), a sidecar without a stored history (an
    /// edit from before history, whose rebuilt node would carry today's time), or a copy it doesn't have.
    pub fn last_edit(&self, copy: Option<&str>) -> Option<Node> {
        let h: History = serde_json::from_value(self.sidecar.get("history")?.clone()).ok()?;
        let head = match copy {
            Some(id) => &h.copy(id)?.head,
            None => &h.head,
        };
        h.node(head).filter(|n| n.id != ORIGINAL).cloned()
    }

    fn set_history(&mut self, h: &History) -> Result<()> {
        let obj = self
            .sidecar
            .as_object_mut()
            .expect("sc:Sidecar is an object");
        obj.insert("history".into(), serde_json::to_value(h)?);
        Ok(())
    }

    /// Save `c.edit` as a node of the history and make it the current edit.
    pub fn commit(&mut self, c: &Commit, source_sha1: &str) -> Result<Committed> {
        self.commit_to(None, c, source_sha1)
    }

    /// `commit`, to a virtual copy for `Some`: only that copy's head moves, and `sc:Edit` — the photo's own
    /// edit, which other programs read — stays as it is.
    pub fn commit_to(
        &mut self,
        copy: Option<&str>,
        c: &Commit,
        source_sha1: &str,
    ) -> Result<Committed> {
        let mut h = self.history();
        let exported = self.exported_etags();
        let done = h.with_copy(copy, |h| h.commit(c, &exported))?;
        if copy.is_none() {
            match done.merged {
                // The head is the two put together, not what was sent.
                Some(_) => self.set_edit(&h.edit_of(&h.head)?, source_sha1)?,
                None => self.set_edit(c.edit, source_sha1)?,
            }
        }
        self.set_history(&h)?;
        Ok(done)
    }

    /// Make an earlier version — or the original — current again. Nothing is removed from the history.
    pub fn checkout(&mut self, id: &str, source_sha1: &str) -> Result<()> {
        self.checkout_to(None, id, source_sha1)
    }

    /// `checkout` for a virtual copy, for `Some`.
    pub fn checkout_to(&mut self, copy: Option<&str>, id: &str, source_sha1: &str) -> Result<()> {
        let mut h = self.history();
        let edit = h.with_copy(copy, |h| h.checkout(id))?;
        if copy.is_none() {
            self.set_edit(&edit, source_sha1)?;
        }
        self.set_history(&h)
    }

    /// A new virtual copy of this photo, starting from `from` (a version id; the photo's current one for `None`).
    pub fn add_copy(&mut self, name: &str, from: Option<&str>) -> Result<VirtualCopy> {
        let mut h = self.history();
        let from = from.map(String::from).unwrap_or_else(|| h.head.clone());
        let c = h.add_copy(name, &from)?;
        self.set_history(&h)?;
        Ok(c)
    }

    pub fn rename_copy(&mut self, id: &str, name: &str) -> Result<()> {
        let mut h = self.history();
        h.rename_copy(id, name)?;
        self.set_history(&h)
    }

    pub fn remove_copy(&mut self, id: &str) -> Result<()> {
        let mut h = self.history();
        h.remove_copy(id)?;
        self.set_history(&h)
    }

    /// Delete everything after version `id` and make it current — for virtual copy `copy`, or the photo for
    /// `None`. On the original this is the reset: the photo is left with its one untouched version. It cannot
    /// be undone.
    pub fn delete_after_to(
        &mut self,
        copy: Option<&str>,
        id: &str,
        source_sha1: &str,
    ) -> Result<Deleted> {
        let mut h = self.history();
        let deleted = h.delete_after(copy, id)?;
        if copy.is_none() || deleted.photo_moved {
            self.set_edit(&h.version_of(&h.head)?, source_sha1)?;
        }
        self.set_history(&h)?;
        Ok(deleted)
    }

    pub fn label(&mut self, id: &str, label: Option<String>) -> Result<()> {
        let mut h = self.history();
        h.set_label(id, label)?;
        self.set_history(&h)
    }

    /// ETags recorded by `sc:Exports`: the edits exports were made from.
    pub fn exported_etags(&self) -> Vec<String> {
        self.exports()
            .iter()
            .filter_map(|e| e["editEtag"].as_str().map(String::from))
            .collect()
    }
}
