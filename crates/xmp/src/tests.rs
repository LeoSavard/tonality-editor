// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
use super::*;

const LIGHTROOM: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Adobe XMP Core 5.6-c140">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
   xmp:Rating="4"
   crs:Exposure2012="+0.35"
   crs:Temperature="5200">
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;

fn fixture(dir: &Path, name: &str) -> PathBuf {
    let original = dir.join(name);
    std::fs::write(&original, b"raw bytes").unwrap();
    original
}

/// `sc:Sidecar` from an image's embedded XMP.
fn read_from_image(path: &Path) -> Result<Value> {
    register()?;
    let mut file = XmpFile::new()?;
    file.open_file(
        path,
        OpenFileOptions::default().for_read().use_smart_handler(),
    )?;
    let meta = file.xmp().context("no XMP in image")?;
    Ok(read_node(&meta, ROOT, "sidecar"))
}

/// An export carries the edit that made it, in the same shape the sidecar stores, beside whatever XMP the
/// file already had.
#[test]
fn an_export_carries_its_edit() {
    let tmp = tempfile::tempdir().unwrap();
    let jpeg = tmp.path().join("DSC_1234-v1.jpg");
    let mut bytes = Vec::new();
    jpeg_encoder::Encoder::new(&mut bytes, 90)
        .encode(&[128u8; 8 * 8 * 3], 8, 8, jpeg_encoder::ColorType::Rgb)
        .unwrap();
    std::fs::write(&jpeg, bytes).unwrap();
    let mut edit = EditParams::default();
    edit.exposure.ev = 0.65;
    let sidecar = serde_json::json!({ "edit": serde_json::to_value(&edit).unwrap(), "source": { "file": "DSC_1234.NEF" } });
    embed_in_image(&jpeg, &sidecar).unwrap();
    let back = read_from_image(&jpeg).unwrap();
    assert_eq!(back["source"]["file"], "DSC_1234.NEF");
    assert_eq!(
        serde_json::from_value::<EditParams>(back["edit"].clone()).unwrap(),
        edit
    );
}

/// Masks go through the file and come back, and removing the last one removes it from the file.
#[test]
fn masks_round_trip_and_can_be_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = [tmp.path().canonicalize().unwrap()];
    let original = fixture(tmp.path(), "DSC_2.NEF");
    let mut edit = EditParams::default();
    edit.masks.push(tonality_color::params::MaskAdjustment {
        mask: "subject".into(),
        invert: true,
        exposure: 0.5,
        contrast: -20.0,
        ..Default::default()
    });
    edit.masks.push(tonality_color::params::MaskAdjustment {
        mask: "skin".into(),
        temperature: 15.0,
        amount: 60.0,
        ..Default::default()
    });
    update(&original, &roots, |d| d.set_edit(&edit, "x")).unwrap();
    assert_eq!(SidecarDoc::load(&original).unwrap().edit(), edit);
    edit.masks.clear();
    update(&original, &roots, |d| d.set_edit(&edit, "x")).unwrap();
    let doc = SidecarDoc::load(&original).unwrap();
    assert_eq!(doc.edit(), edit);
    assert!(doc.sidecar["edit"].get("masks").is_none());
}

/// Geometry and mask layers with strokes, curves and a mixer go through the file and come back exactly — points
/// are arrays inside structs inside an array — and a geometry reset removes it from the file.
#[test]
fn geometry_and_brushed_layers_round_trip() {
    use tonality_color::geometry::{Crop, Geometry};
    use tonality_color::params::{MaskAdjustment, Stroke};
    let tmp = tempfile::tempdir().unwrap();
    let roots = [tmp.path().canonicalize().unwrap()];
    let original = fixture(tmp.path(), "DSC_3.NEF");
    let mut edit = EditParams {
        geometry: Some(Geometry {
            rotate: 1,
            angle: -2.5,
            vertical: 30.0,
            crop: Crop {
                left: 0.1,
                top: 0.05,
                right: 0.9,
                bottom: 0.95,
            },
            ratio: 0.8,
            ..Default::default()
        }),
        ..Default::default()
    };
    let mut layer = MaskAdjustment {
        mask: "brush".into(),
        whites: -20.0,
        curve: vec![[0.0, 0.0], [0.75, 0.8], [1.0, 1.0]],
        ..Default::default()
    };
    layer.mixer.blue.saturation = 40.0;
    layer.strokes = vec![
        Stroke {
            radius: 0.03,
            feather: 0.5,
            flow: 1.0,
            points: vec![[0.1234, 0.5], [0.2, 0.55], [0.31, 0.6]],
            ..Default::default()
        },
        Stroke {
            erase: true,
            radius: 0.01,
            feather: 0.0,
            flow: 0.4,
            points: vec![[0.25, 0.5]],
        },
    ];
    edit.masks.push(layer);
    update(&original, &roots, |d| d.set_edit(&edit, "x")).unwrap();
    let doc = SidecarDoc::load(&original).unwrap();
    assert_eq!(doc.edit(), edit);
    assert_eq!(doc.etag(), etag_of(&edit));
    edit.geometry = None;
    update(&original, &roots, |d| d.set_edit(&edit, "x")).unwrap();
    let doc = SidecarDoc::load(&original).unwrap();
    assert_eq!(doc.edit(), edit);
    assert!(doc.sidecar["edit"].get("geometry").is_none());
}

#[test]
fn unix_seconds_format_as_rfc3339() {
    assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
    assert_eq!(rfc3339(951868800), "2000-03-01T00:00:00Z");
    assert_eq!(rfc3339(1785349800), "2026-07-29T18:30:00Z");
}

#[test]
fn creates_reads_back_and_keeps_etag() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = [tmp.path().canonicalize().unwrap()];
    let original = fixture(tmp.path(), "DSC_1234.NEF");
    let mut edit = EditParams::default();
    edit.exposure.ev = 0.65;
    edit.mixer.blue.luminance = -35.0;
    edit.tone.curve = vec![[0.0, 0.0], [0.25, 0.215], [1.0, 1.0]];
    let etag = update(&original, &roots, |d| d.set_edit(&edit, "9b2f")).unwrap();
    assert!(tmp.path().join("DSC_1234.NEF.xmp").exists());

    let doc = SidecarDoc::load(&original).unwrap();
    assert_eq!(doc.edit(), edit);
    assert_eq!(doc.etag(), etag);
    assert_eq!(doc.sidecar["sourceSha1"], "9b2f");
    assert_eq!(doc.process_version(), Some(PROCESS_VERSION as u64));
}

#[test]
fn lens_round_trips_and_is_absent_from_disk_when_off() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = [tmp.path().canonicalize().unwrap()];
    let original = fixture(tmp.path(), "f.NEF");
    update(&original, &roots, |d| {
        d.set_edit(&EditParams::default(), "x")
    })
    .unwrap();
    let text = std::fs::read_to_string(tmp.path().join("f.NEF.xmp")).unwrap();
    assert!(
        !text.contains("Lens"),
        "no sc:Lens should be written while lens is absent: {text}"
    );

    let edit = EditParams {
        lens: Some(tonality_color::params::Lens {
            profile: "fujifilm/xf16mmf14".into(),
            distortion: 80.0,
            ..Default::default()
        }),
        ..EditParams::default()
    };
    update(&original, &roots, |d| d.set_edit(&edit, "x")).unwrap();
    let doc = SidecarDoc::load(&original).unwrap();
    assert_eq!(doc.edit(), edit);
    assert_eq!(doc.edit().lens.unwrap().profile, "fujifilm/xf16mmf14");
}

#[test]
fn preserves_lightroom_fields_and_uses_the_existing_stem_sidecar() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = [tmp.path().canonicalize().unwrap()];
    let original = fixture(tmp.path(), "IMG_2411.CR2");
    std::fs::write(tmp.path().join("IMG_2411.xmp"), LIGHTROOM).unwrap();
    update(&original, &roots, |d| {
        d.set_edit(&EditParams::default(), "abc")
    })
    .unwrap();
    assert!(!tmp.path().join("IMG_2411.CR2.xmp").exists());
    let text = std::fs::read_to_string(tmp.path().join("IMG_2411.xmp")).unwrap();
    assert!(
        text.contains("crs:Exposure2012=\"+0.35\"")
            || text.contains("<crs:Exposure2012>+0.35</crs:Exposure2012>"),
        "{text}"
    );
    assert!(
        text.contains("xmp:Rating") && text.contains("sc:Sidecar"),
        "{text}"
    );
}

#[test]
fn keeps_fields_from_a_newer_sidecar_and_exports() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = [tmp.path().canonicalize().unwrap()];
    let original = fixture(tmp.path(), "a.RAF");
    update(&original, &roots, |d| {
        d.set_edit(&EditParams::default(), "x")?;
        d.sidecar["edit"]["masks"] = serde_json::json!([{ "kind": "radial", "exposure": 0.5 }]);
        d.record_export(
            serde_json::json!({ "version": 1, "editEtag": "123456", "file": "a-v1.jpg" }),
        );
        Ok(())
    })
    .unwrap();
    // Edited here the way the editor edits: loaded, changed, saved.
    let mut edit = SidecarDoc::load(&original).unwrap().edit();
    assert!(
        !edit.masks[0].renders(),
        "a mask of a kind this version doesn't know is carried, not rendered"
    );
    edit.exposure.ev = -1.0;
    update(&original, &roots, |d| d.set_edit(&edit, "x")).unwrap();
    let doc = SidecarDoc::load(&original).unwrap();
    assert_eq!(doc.edit().exposure.ev, -1.0);
    assert_eq!(doc.sidecar["edit"]["masks"][0]["kind"], "radial");
    assert_eq!(doc.sidecar["edit"]["masks"][0]["exposure"], 0.5);
    assert_eq!(
        doc.exports()[0]["editEtag"],
        "123456",
        "all-digit ETags stay strings"
    );
}

/// An export downloaded and later sent to Immich (by an older Tonalité) is one file: the second record fills the
/// first in rather than making a second version of the same render, and keeps the time the file was made.
#[test]
fn recording_the_same_render_twice_fills_one_entry_in() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = [tmp.path().canonicalize().unwrap()];
    let original = fixture(tmp.path(), "c.NEF");
    let entry = |immich: Value, exported: &str| {
        serde_json::json!({
            "version": 1, "editEtag": "abc", "file": "c-v1.jpg", "format": "jpeg", "colorSpace": "srgb",
            "quality": 92, "longEdge": null, "exported": exported, "immichAssetId": immich,
        })
    };
    update(&original, &roots, |d| {
        d.set_edit(&EditParams::default(), "x")?;
        d.record_export(entry(Value::Null, "2026-10-19T10:00:00Z"));
        Ok(())
    })
    .unwrap();
    update(&original, &roots, |d| {
        d.record_export(entry(Value::from("im-1"), "2026-10-19T10:00:00Z"));
        // Another size of the same edit is its own file, and its own entry.
        d.record_export(serde_json::json!({
            "version": 1, "editEtag": "abc", "file": "c-v1-2048px.jpg", "format": "jpeg", "colorSpace": "srgb",
            "quality": 92, "longEdge": 2048, "exported": "2026-10-19T11:00:00Z", "immichAssetId": Value::Null,
        }));
        Ok(())
    })
    .unwrap();
    let exports = SidecarDoc::load(&original).unwrap().exports();
    assert_eq!(exports.len(), 2, "{exports:#?}");
    assert_eq!(exports[0]["immichAssetId"], "im-1");
    assert_eq!(
        exports[0]["exported"], "2026-10-19T10:00:00Z",
        "the file was rendered then; the upload didn't remake it"
    );
    assert_eq!(exports[1]["file"], "c-v1-2048px.jpg");
    assert_eq!(exports[1]["longEdge"], 2048);
    assert!(
        exports[1].get("immichAssetId").is_none(),
        "a null field isn't written, and reads back absent"
    );
}

/// A photo nobody has edited has no `sc:Edit`, and must read back as today's defaults — not as an edit
/// migrated from version 1. The baseline exposure made this visible: a migrated default carries no baseline,
/// so every untouched photo would have rendered a stop darker than an edited one and picked up a stray
/// `Imported` node in its history for an edit it never had.
#[test]
fn a_sidecar_with_no_edit_reads_back_as_the_current_defaults() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = [tmp.path().canonicalize().unwrap()];
    let original = fixture(tmp.path(), "fresh.NEF");
    assert_eq!(
        SidecarDoc::load(&original).unwrap().edit(),
        EditParams::default(),
        "no sidecar at all"
    );
    update(&original, &roots, |d| {
        d.sidecar["sourceSha1"] = serde_json::json!("abc");
        Ok(())
    })
    .unwrap();
    let doc = SidecarDoc::load(&original).unwrap();
    assert!(doc.sidecar.get("edit").is_none(), "nothing stored an edit");
    assert_eq!(doc.edit(), EditParams::default());
    assert_eq!(
        doc.history().nodes.len(),
        1,
        "the original alone: no edit means no imported node"
    );
}

#[test]
fn newer_process_version_is_read_only() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = [tmp.path().canonicalize().unwrap()];
    let original = fixture(tmp.path(), "b.NEF");
    update(&original, &roots, |d| {
        d.set_edit(&EditParams::default(), "x")?;
        d.sidecar["processVersion"] = serde_json::json!(99);
        Ok(())
    })
    .unwrap();
    let mut doc = SidecarDoc::load(&original).unwrap();
    assert!(doc.is_read_only());
    assert!(doc.set_edit(&EditParams::default(), "x").is_err());
}

#[test]
fn refuses_to_write_outside_roots() {
    let tmp = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let original = fixture(tmp.path(), "c.NEF");
    let err = update(&original, &[other.path().canonicalize().unwrap()], |d| {
        d.set_edit(&EditParams::default(), "x")
    })
    .unwrap_err();
    assert!(err.to_string().contains("outside"), "{err}");
}

#[test]
fn detects_a_concurrent_write() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = [tmp.path().canonicalize().unwrap()];
    let original = fixture(tmp.path(), "d.NEF");
    update(&original, &roots, |d| {
        d.set_edit(&EditParams::default(), "x")
    })
    .unwrap();
    let mut doc = SidecarDoc::load(&original).unwrap();
    doc.set_edit(&EditParams::default(), "x").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(tmp.path().join("d.NEF.xmp"), LIGHTROOM).unwrap();
    let err = doc.save(&original, &roots).unwrap_err();
    assert!(err.downcast_ref::<SidecarError>().is_some());
}

/// Saves of one sidecar from several threads at once each start from the one before: none is lost to another written
/// at the same moment, and none fails as changed on disk (the stress test, two sessions saving one photo at once).
#[test]
fn saves_at_the_same_moment_are_all_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = [tmp.path().canonicalize().unwrap()];
    let original = fixture(tmp.path(), "race.NEF");
    update(&original, &roots, |d| {
        d.set_edit(&EditParams::default(), "x")
    })
    .unwrap();
    let (threads, each) = (8, 12);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                for _ in 0..each {
                    update(&original, &roots, |d| {
                        let n = d.sidecar["stressCount"].as_u64().unwrap_or(0);
                        d.sidecar["stressCount"] = Value::from(n + 1);
                        Ok(())
                    })
                    .unwrap();
                }
            });
        }
    });
    let doc = SidecarDoc::load(&original).unwrap();
    assert_eq!(doc.sidecar["stressCount"].as_u64(), Some(threads * each));
}

/// With exiftool available (it is in the dev image), the tag names another program reading the sidecar would
/// merge (Immich, for one) contain no standard ones.
#[test]
fn exiftool_sees_only_prefixed_tag_names() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = [tmp.path().canonicalize().unwrap()];
    let original = fixture(tmp.path(), "e.NEF");
    update(&original, &roots, |d| {
        d.set_edit(&EditParams::default(), "x")
    })
    .unwrap();
    let Ok(out) = std::process::Command::new("exiftool")
        .args(["-j", "-XMP-sc:all"])
        .arg(tmp.path().join("e.NEF.xmp"))
        .output()
    else {
        eprintln!("exiftool not installed; skipping");
        return;
    };
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    let keys: Vec<&String> = json[0]
        .as_object()
        .unwrap()
        .keys()
        .filter(|k| *k != "SourceFile")
        .collect();
    assert!(!keys.is_empty());
    for k in keys {
        assert!(
            k.starts_with("Sidecar"),
            "exiftool reports `{k}`, which could collide with a standard tag"
        );
    }
}

/// The failure this was written for: a library folder owned by root (Immich's internal library was one) while
/// the server runs as the photo owner, so creating the sidecar fails with `Permission denied (os error 13)` — after the edit
/// has been made. `writable_beside` answers before it, and `save` names the folder rather than the errno.
#[test]
fn an_unwritable_folder_is_reported_up_front_and_by_name() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let roots = [tmp.path().canonicalize().unwrap()];
    let dir = tmp.path().join("readonly");
    std::fs::create_dir(&dir).unwrap();
    let original = fixture(&dir, "r.NEF");
    assert!(
        crate::writable_beside(&original),
        "a normal folder takes a sidecar"
    );

    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    // Running as root ignores the mode bits entirely, so there is nothing to test there.
    if crate::writable_beside(&original) {
        eprintln!("running as root; skipping");
        return;
    }

    let err = update(&original, &roots, |d| {
        d.set_edit(&EditParams::default(), "x")
    })
    .unwrap_err();
    assert!(
        matches!(
            err.downcast_ref::<crate::SidecarError>(),
            Some(crate::SidecarError::NotWritable { .. })
        ),
        "expected NotWritable, got {err:#}"
    );
    assert!(
        err.to_string().contains("readonly"),
        "the message should name the folder: {err}"
    );
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
}

mod history {
    use super::*;
    use crate::history::{AMEND_WINDOW_S, MAX_NODES, ORIGINAL};

    fn ev(v: f64) -> EditParams {
        let mut e = EditParams::default();
        e.exposure.ev = v;
        e
    }

    fn save(h: &mut History, edit: &EditParams, base: &str) -> Committed {
        h.commit(
            &Commit {
                edit,
                base,
                checkpoint: false,
                session: Some("tab"),
                user: None,
                by: None,
                resolves: None,
            },
            &[],
        )
        .unwrap()
    }

    /// Everything goes through the real file: ids, ETags and labels must come back as strings, deltas as
    /// the numbers they were, and a cleared optional field as cleared.
    #[test]
    fn the_tree_round_trips_through_the_sidecar_file() {
        let tmp = tempfile::tempdir().unwrap();
        let roots = [tmp.path().canonicalize().unwrap()];
        let original = fixture(tmp.path(), "IMG_1.HEIC");
        let with_lens = EditParams {
            lens: Some(tonality_color::params::Lens {
                profile: "a/b".into(),
                ..Default::default()
            }),
            ..ev(0.5)
        };
        let edits = [ev(0.25), with_lens, ev(-1.0)];
        let mut heads = Vec::new();
        for e in &edits {
            let base = SidecarDoc::load(&original).unwrap().history().head;
            update(&original, &roots, |d| {
                heads.push(
                    d.commit(
                        &Commit {
                            edit: e,
                            base: &base,
                            checkpoint: false,
                            session: None,
                            user: Some("Léo"),
                            by: None,
                            resolves: None,
                        },
                        "sha",
                    )?
                    .head,
                );
                Ok(())
            })
            .unwrap();
        }
        update(&original, &roots, |d| {
            d.label(&heads[1], Some("1234e5".into()))
        })
        .unwrap();

        let doc = SidecarDoc::load(&original).unwrap();
        let h = doc.history();
        assert_eq!(h.nodes.len(), 4, "the original and three saves");
        assert_eq!(h.head, heads[2]);
        for (id, e) in heads.iter().zip(&edits) {
            assert_eq!(&h.edit_of(id).unwrap(), e, "node {id}");
        }
        assert_eq!(h.edit_of(ORIGINAL).unwrap(), EditParams::default());
        assert_eq!(
            h.node(&heads[1]).unwrap().label.as_deref(),
            Some("1234e5"),
            "a label that looks like a number stays text"
        );
        assert_eq!(
            h.edit_of(&heads[2]).unwrap().lens,
            None,
            "turning lens correction off survives the file"
        );
        assert_eq!(
            doc.edit(),
            edits[2],
            "sc:Edit is still the current edit on its own"
        );
    }

    /// Where each save came from (`by`) survives the file, and is what `last_edit` gives back; a node from before
    /// it was kept, without one, still reads; a photo never edited has no last edit.
    #[test]
    fn where_a_save_came_from_round_trips_through_the_sidecar_file() {
        let tmp = tempfile::tempdir().unwrap();
        let roots = [tmp.path().canonicalize().unwrap()];
        let original = fixture(tmp.path(), "IMG_1.HEIC");
        assert!(
            SidecarDoc::load(&original)
                .unwrap()
                .last_edit(None)
                .is_none()
        );
        let mut heads = Vec::new();
        for (e, by) in [(ev(0.25), "device:abc123"), (ev(0.5), "web")] {
            let base = SidecarDoc::load(&original).unwrap().history().head;
            update(&original, &roots, |d| {
                heads.push(
                    d.commit(
                        &Commit {
                            edit: &e,
                            base: &base,
                            checkpoint: false,
                            session: Some("tab"),
                            user: None,
                            by: Some(by),
                            resolves: None,
                        },
                        "sha",
                    )?
                    .head,
                );
                Ok(())
            })
            .unwrap();
        }
        let doc = SidecarDoc::load(&original).unwrap();
        let h = doc.history();
        assert_eq!(h.node(ORIGINAL).unwrap().by, None);
        assert_eq!(
            h.node(&heads[0]).unwrap().by.as_deref(),
            Some("device:abc123")
        );
        assert_eq!(h.node(&heads[1]).unwrap().by.as_deref(), Some("web"));
        let last = doc.last_edit(None).unwrap();
        assert_eq!(
            (last.id.as_str(), last.by.as_deref()),
            (heads[1].as_str(), Some("web"))
        );

        // A history written before `by`: its nodes read, without it.
        update(&original, &roots, |d| {
            for n in d.sidecar["history"]["nodes"].as_array_mut().unwrap() {
                n.as_object_mut().unwrap().remove("by");
            }
            Ok(())
        })
        .unwrap();
        let doc = SidecarDoc::load(&original).unwrap();
        let last = doc.last_edit(None).unwrap();
        assert_eq!((last.id.as_str(), last.by), (heads[1].as_str(), None));
        assert_eq!(doc.history().nodes.len(), 3);

        // Back at the original: nothing to say.
        update(&original, &roots, |d| d.checkout(ORIGINAL, "sha")).unwrap();
        assert!(
            SidecarDoc::load(&original)
                .unwrap()
                .last_edit(None)
                .is_none()
        );
    }

    /// A save that merges records where it came from on both nodes it makes, and `by` plays no part in whether
    /// two saves merge, fork or amend.
    #[test]
    fn where_a_save_came_from_is_only_recorded() {
        let commit = |h: &mut History, edit: &EditParams, base: &str, by: &str| {
            h.commit(
                &Commit {
                    edit,
                    base,
                    checkpoint: true,
                    session: Some("phone"),
                    user: None,
                    by: Some(by),
                    resolves: None,
                },
                &[],
            )
            .unwrap()
        };
        let mut h = History::begin(&EditParams::default());
        let a = commit(&mut h, &ev(0.5), ORIGINAL, "web").head;
        // The same session's checkpoint amends, whatever `by` says.
        let a2 = commit(&mut h, &ev(0.75), &a, "web").head;
        assert_eq!(a, a2);
        let b = save(&mut h, &ev(1.0), &a).head;
        assert_ne!(b, a);
        let mut late = ev(0.75);
        late.saturation = 20.0;
        let done = commit(&mut h, &late, &a, "device:p1");
        let merged = done.merged.expect("different settings merge");
        let node = h.node(&merged.node).unwrap();
        assert_eq!(node.by.as_deref(), Some("device:p1"));
        assert_eq!(
            h.node(&merged.from[1]).unwrap().by.as_deref(),
            Some("device:p1")
        );
        assert_eq!(h.node(&b).unwrap().by, None);
    }

    /// A version that drops something an earlier one had — the geometry reset, the last mask removed — comes
    /// back without it: a field left out at its default is a change too.
    #[test]
    fn a_field_left_out_is_removed_in_the_version_that_left_it_out() {
        let mut h = History::begin(&EditParams::default());
        let shaped = EditParams {
            geometry: Some(tonality_color::geometry::Geometry {
                angle: 3.0,
                ..Default::default()
            }),
            masks: vec![tonality_color::params::MaskAdjustment {
                mask: "subject".into(),
                exposure: 1.0,
                ..Default::default()
            }],
            ..ev(0.5)
        };
        let a = save(&mut h, &shaped, ORIGINAL).head;
        let b = save(&mut h, &ev(0.5), &a).head;
        assert_eq!(h.edit_of(&a).unwrap(), shaped);
        assert_eq!(h.edit_of(&b).unwrap(), ev(0.5));
        let removed = &h.node(&b).unwrap().removed;
        assert!(
            removed.contains(&"geometry".to_string()) && removed.contains(&"masks".to_string()),
            "{removed:?}"
        );
    }

    #[test]
    fn reverting_to_the_original_keeps_everything() {
        let mut h = History::begin(&EditParams::default());
        let a = save(&mut h, &ev(1.0), ORIGINAL).head;
        assert_eq!(h.checkout(ORIGINAL).unwrap(), EditParams::default());
        assert_eq!(h.head, ORIGINAL);
        assert_eq!(
            h.edit_of(&a).unwrap(),
            ev(1.0),
            "the reverted version is still there"
        );
    }

    /// Going back and changing something branches; it never discards what came after.
    #[test]
    fn editing_an_older_version_branches() {
        let mut h = History::begin(&EditParams::default());
        let a = save(&mut h, &ev(1.0), ORIGINAL).head;
        let b = save(&mut h, &ev(2.0), &a).head;
        h.checkout(&a).unwrap();
        let c = save(&mut h, &ev(-1.0), &a);
        assert!(!c.forked, "checking out and editing is not a conflict");
        assert_eq!(
            h.nodes
                .iter()
                .filter(|n| n.parent.as_deref() == Some(a.as_str()))
                .count(),
            2
        );
        assert_eq!(h.edit_of(&b).unwrap(), ev(2.0));
        assert_eq!(h.edit_of(&c.head).unwrap(), ev(-1.0));
    }

    /// Two devices saving from the same version used to make one of them choose whose edit to throw away.
    #[test]
    fn two_devices_saving_from_the_same_version_fork() {
        let mut h = History::begin(&EditParams::default());
        let phone = h
            .commit(
                &Commit {
                    edit: &ev(1.0),
                    base: ORIGINAL,
                    checkpoint: false,
                    session: Some("phone"),
                    user: None,
                    by: None,
                    resolves: None,
                },
                &[],
            )
            .unwrap();
        let desk = h
            .commit(
                &Commit {
                    edit: &ev(-1.0),
                    base: ORIGINAL,
                    checkpoint: false,
                    session: Some("desk"),
                    user: None,
                    by: None,
                    resolves: None,
                },
                &[],
            )
            .unwrap();
        assert!(!phone.forked && desk.forked);
        assert_eq!(h.head, desk.head);
        assert_eq!(
            h.edit_of(&phone.head).unwrap(),
            ev(1.0),
            "the phone's edit is kept"
        );
    }

    fn save_as(h: &mut History, edit: &EditParams, base: &str, session: &str) -> Committed {
        h.commit(
            &Commit {
                edit,
                base,
                checkpoint: false,
                session: Some(session),
                user: None,
                by: None,
                resolves: None,
            },
            &[],
        )
        .unwrap()
    }

    fn saturated(e: EditParams, s: f64) -> EditParams {
        EditParams { saturation: s, ..e }
    }

    /// A device that saved from an older version gets what was saved since as well, as git merges.
    #[test]
    fn a_save_from_an_older_version_is_merged_with_what_came_since() {
        let mut h = History::begin(&EditParams::default());
        let phone = save_as(&mut h, &ev(1.0), ORIGINAL, "phone");
        let desk = save_as(
            &mut h,
            &saturated(EditParams::default(), 20.0),
            ORIGINAL,
            "desk",
        );
        assert!(!desk.forked && desk.conflict.is_none());
        let merged = desk.merged.expect("merged");
        assert_eq!(merged.node, h.head);
        assert_eq!(merged.from[0], phone.head);
        assert_eq!(h.edit_of(&h.head).unwrap(), saturated(ev(1.0), 20.0));
        assert_eq!(
            h.edit_of(&merged.from[1]).unwrap(),
            saturated(EditParams::default(), 20.0),
            "the desk's own save is kept as it was made"
        );
        assert_eq!(
            h.node(&h.head).unwrap().merged.as_deref(),
            Some(merged.from[1].as_str())
        );
    }

    /// Setting the same thing on both sides is no clash.
    #[test]
    fn the_same_change_on_both_sides_merges() {
        let mut h = History::begin(&EditParams::default());
        let phone = save_as(&mut h, &ev(1.0), ORIGINAL, "phone");
        let desk = save_as(&mut h, &saturated(ev(1.0), 20.0), ORIGINAL, "desk");
        assert!(desk.conflict.is_none());
        assert_eq!(desk.merged.unwrap().from[0], phone.head);
        assert_eq!(h.edit_of(&h.head).unwrap(), saturated(ev(1.0), 20.0));
        // Nothing new at all: the head stays.
        let mut h = History::begin(&EditParams::default());
        let phone = save_as(&mut h, &saturated(ev(1.0), 20.0), ORIGINAL, "phone");
        let desk = save_as(&mut h, &ev(1.0), ORIGINAL, "desk");
        assert_eq!(desk.merged.unwrap().node, phone.head);
        assert_eq!(h.head, phone.head);
    }

    /// Both changed one setting differently: the save is kept as a branch, and the clash goes back to choose.
    #[test]
    fn clashing_saves_fork_and_say_what_clashed() {
        let mut h = History::begin(&EditParams::default());
        let phone = save_as(&mut h, &saturated(ev(1.0), 10.0), ORIGINAL, "phone");
        let desk = save_as(&mut h, &saturated(ev(-1.0), 10.0), ORIGINAL, "desk");
        assert!(desk.forked && desk.merged.is_none());
        let conflict = desk.conflict.expect("a conflict");
        assert_eq!(conflict.base, ORIGINAL);
        assert_eq!(conflict.theirs, phone.head);
        assert_eq!(conflict.yours, desk.head);
        assert_eq!(h.head, desk.head, "the save is current, as a fork was");
        assert_eq!(
            conflict.settings.len(),
            1,
            "saturation agrees: {:?}",
            conflict.settings
        );
        let clash = &conflict.settings[0];
        assert_eq!(clash.path, "exposure.ev");
        assert_eq!(
            (&clash.base, &clash.theirs, &clash.yours),
            (
                &serde_json::json!(0.0),
                &serde_json::json!(1.0),
                &serde_json::json!(-1.0)
            )
        );

        // The person picks, and saves on top of theirs.
        let resolved = h
            .commit(
                &Commit {
                    edit: &saturated(ev(0.5), 10.0),
                    base: &conflict.theirs,
                    checkpoint: false,
                    session: Some("desk"),
                    user: None,
                    by: None,
                    resolves: Some(&conflict.yours),
                },
                &[],
            )
            .unwrap();
        assert!(!resolved.forked && resolved.conflict.is_none());
        let merged = resolved.merged.expect("recorded as a merge");
        assert_eq!(
            merged.from,
            [conflict.theirs.clone(), conflict.yours.clone()]
        );
        assert_eq!(h.head, merged.node);
        assert_eq!(
            h.node(&h.head).unwrap().parent.as_deref(),
            Some(conflict.theirs.as_str())
        );
        assert_eq!(h.edit_of(&h.head).unwrap(), saturated(ev(0.5), 10.0));

        // Sent again (the answer was lost): nothing new, and the same answer.
        let count = h.nodes.len();
        let again = h
            .commit(
                &Commit {
                    edit: &saturated(ev(0.5), 10.0),
                    base: &conflict.theirs,
                    checkpoint: false,
                    session: Some("desk"),
                    user: None,
                    by: None,
                    resolves: Some(&conflict.yours),
                },
                &[],
            )
            .unwrap();
        assert_eq!(h.nodes.len(), count, "no duplicate");
        assert_eq!(again.merged.unwrap(), merged);
    }

    /// A save from an older version that changed nothing leaves what came since in place: it doesn't take the photo
    /// back (that is a checkout), and answers with the head, as a merge that brought nothing.
    #[test]
    fn an_unchanged_save_from_an_older_version_undoes_nothing() {
        let mut h = History::begin(&EditParams::default());
        let phone = save_as(&mut h, &ev(1.0), ORIGINAL, "phone");
        let count = h.nodes.len();
        let desk = save_as(&mut h, &EditParams::default(), ORIGINAL, "desk");
        assert_eq!(h.head, phone.head, "the phone's save is still current");
        assert_eq!(h.nodes.len(), count);
        let m = desk.merged.expect("answered as a merge");
        assert_eq!(m.node, phone.head);
        assert!(!desk.forked && desk.conflict.is_none());
    }

    /// A save sent again after its answer was lost adds nothing.
    #[test]
    fn a_save_sent_again_adds_nothing() {
        let mut h = History::begin(&EditParams::default());
        let first = save_as(&mut h, &ev(1.0), ORIGINAL, "phone");
        let count = h.nodes.len();
        let again = save_as(&mut h, &ev(1.0), ORIGINAL, "phone");
        assert_eq!(h.nodes.len(), count);
        assert_eq!(again.head, first.head);
        assert!(!again.forked && again.merged.is_none() && again.conflict.is_none());
    }

    /// A clash reads as the setting the editor shows: temperature on one side and tint on the other are one
    /// white balance, and a value at its default reads null.
    #[test]
    fn a_clash_is_a_whole_setting() {
        let mut h = History::begin(&EditParams::default());
        let mut warm = EditParams::default();
        warm.white_balance.temperature_k = 6500.0;
        let mut green = saturated(EditParams::default(), 15.0);
        green.white_balance.tint = -10.0;
        save_as(&mut h, &warm, ORIGINAL, "phone");
        let desk = save_as(&mut h, &green, ORIGINAL, "desk");
        let conflict = desk.conflict.expect("a conflict");
        let paths: Vec<&str> = conflict.settings.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["whiteBalance"]);
        // Saturation (only the desk's) isn't a clash, and a conflict puts nothing together.
        assert_eq!(h.edit_of(&h.head).unwrap(), green);

        let mut h = History::begin(&EditParams::default());
        save_as(
            &mut h,
            &saturated(EditParams::default(), 15.0),
            ORIGINAL,
            "phone",
        );
        let desk = save_as(
            &mut h,
            &saturated(EditParams::default(), -5.0),
            ORIGINAL,
            "desk",
        );
        let clash = &desk.conflict.unwrap().settings[0];
        assert_eq!(clash.path, "saturation");
        assert_eq!(clash.base, serde_json::Value::Null, "at its default");
    }

    /// A device that goes on from its own save after a merge only meets what the other side did: the merge
    /// remembers it came from that save.
    #[test]
    fn going_on_from_your_own_side_of_a_merge_merges_again() {
        let mut h = History::begin(&EditParams::default());
        save_as(&mut h, &ev(1.0), ORIGINAL, "phone");
        let first = save_as(
            &mut h,
            &saturated(EditParams::default(), 20.0),
            ORIGINAL,
            "desk",
        );
        let mine = first.merged.unwrap().from[1].clone();
        let again = save_as(
            &mut h,
            &saturated(EditParams::default(), 30.0),
            &mine,
            "desk",
        );
        assert!(again.conflict.is_none(), "{:?}", again.conflict);
        assert_eq!(h.edit_of(&h.head).unwrap(), saturated(ev(1.0), 30.0));
    }

    /// A save from a node the head has since gone back past is a plain save there.
    #[test]
    fn a_head_moved_back_is_no_merge() {
        let mut h = History::begin(&EditParams::default());
        let a = save(&mut h, &ev(1.0), ORIGINAL).head;
        h.checkout(ORIGINAL).unwrap();
        let b = save_as(&mut h, &ev(2.0), &a, "other");
        assert!(!b.forked && b.merged.is_none() && b.conflict.is_none());
        assert_eq!(h.head, b.head);
        assert_eq!(h.edit_of(&b.head).unwrap(), ev(2.0));
    }

    #[test]
    fn checkpoints_fold_together_until_sealed() {
        let mut h = History::begin(&EditParams::default());
        let auto = |h: &mut History, v: f64, session: &str| {
            let base = h.head.clone();
            h.commit(
                &Commit {
                    edit: &ev(v),
                    base: &base,
                    checkpoint: true,
                    session: Some(session),
                    user: None,
                    by: None,
                    resolves: None,
                },
                &[],
            )
            .unwrap()
        };
        auto(&mut h, 0.1, "tab");
        auto(&mut h, 0.2, "tab");
        let last = auto(&mut h, 0.3, "tab");
        assert_eq!(h.nodes.len(), 2, "three checkpoints in a row are one step");
        assert_eq!(h.edit_of(&last.head).unwrap(), ev(0.3));

        // Save with nothing new seals the checkpoint rather than adding a copy of it.
        save(&mut h, &ev(0.3), &last.head);
        assert_eq!(
            (h.nodes.len(), h.node(&last.head).unwrap().kind),
            (2, NodeKind::Save)
        );
        auto(&mut h, 0.4, "tab");
        assert_eq!(h.nodes.len(), 3, "a sealed step isn't amended");
        auto(&mut h, 0.5, "other tab");
        assert_eq!(
            h.nodes.len(),
            4,
            "another device's checkpoint never folds into this one"
        );
    }

    /// One step per control run: dragging exposure again folds in, touching contrast starts the next step.
    #[test]
    fn a_checkpoint_folds_only_more_of_the_same_controls() {
        let mut h = History::begin(&EditParams::default());
        let auto = |h: &mut History, e: &EditParams| {
            let base = h.head.clone();
            h.commit(
                &Commit {
                    edit: e,
                    base: &base,
                    checkpoint: true,
                    session: Some("tab"),
                    user: None,
                    by: None,
                    resolves: None,
                },
                &[],
            )
            .unwrap()
        };
        auto(&mut h, &ev(0.2));
        auto(&mut h, &ev(0.4));
        assert_eq!(h.nodes.len(), 2);
        let mut both = ev(0.4);
        both.tone.contrast = 1.2;
        auto(&mut h, &both);
        assert_eq!(h.nodes.len(), 3, "contrast is a new step");
        both.tone.contrast = 1.3;
        auto(&mut h, &both);
        assert_eq!(h.nodes.len(), 3, "and more contrast folds into it");
        assert_eq!(h.edit_of(&h.head).unwrap(), both);
        let before_contrast = h.nodes[1].id.clone();
        auto(&mut h, &ev(0.4));
        assert_eq!(
            (h.nodes.len(), h.head.as_str()),
            (2, before_contrast.as_str()),
            "undoing the contrast step removes it"
        );
    }

    /// The sequence from a real session: white balance, then white balance again with exposure in the same
    /// pause, then only tint, then highlights and shadows. The white balance tweaks are one step, not three.
    #[test]
    fn going_on_with_a_setting_folds_in_whatever_came_with_it() {
        let mut h = History::begin(&EditParams::default());
        let auto = |h: &mut History, e: &EditParams| {
            let base = h.head.clone();
            h.commit(
                &Commit {
                    edit: e,
                    base: &base,
                    checkpoint: true,
                    session: Some("tab"),
                    user: None,
                    by: None,
                    resolves: None,
                },
                &[],
            )
            .unwrap();
        };
        let wb = tonality_color::params::WhiteBalance {
            mode: tonality_color::params::WhiteBalanceMode::Custom,
            temperature_k: 5460.0,
            tint: 15.0,
        };
        let mut e = EditParams {
            white_balance: wb,
            ..Default::default()
        };
        auto(&mut h, &e);
        e.white_balance.temperature_k = 4130.0;
        e.exposure.ev = 1.8;
        auto(&mut h, &e);
        assert_eq!(
            h.nodes.len(),
            2,
            "more white balance, with exposure alongside, is the same step"
        );
        e.white_balance.tint = 10.0;
        auto(&mut h, &e);
        assert_eq!(h.nodes.len(), 2, "tint is the same setting as temperature");
        e.tone.curve = vec![[0.0, 0.0], [0.25, 0.3], [0.75, 0.7], [1.0, 1.0]];
        auto(&mut h, &e);
        assert_eq!(
            h.nodes.len(),
            3,
            "a setting the step never touched starts the next one"
        );
        assert_eq!(
            h.edit_of(&h.nodes[1].id)
                .unwrap()
                .white_balance
                .temperature_k,
            4130.0
        );
        assert_eq!(h.edit_of(&h.head).unwrap(), e);
    }

    #[test]
    fn a_checkpoint_that_was_exported_or_is_old_is_not_amended() {
        let mut h = History::begin(&EditParams::default());
        let first = h
            .commit(
                &Commit {
                    edit: &ev(0.1),
                    base: ORIGINAL,
                    checkpoint: true,
                    session: Some("t"),
                    user: None,
                    by: None,
                    resolves: None,
                },
                &[],
            )
            .unwrap();
        let exported = [h.node(&first.head).unwrap().etag.clone()];
        h.commit(
            &Commit {
                edit: &ev(0.2),
                base: &first.head,
                checkpoint: true,
                session: Some("t"),
                user: None,
                by: None,
                resolves: None,
            },
            &exported,
        )
        .unwrap();
        assert_eq!(
            h.nodes.len(),
            3,
            "the exported version stays what was exported"
        );

        let mut h = History::begin(&EditParams::default());
        let first = h
            .commit(
                &Commit {
                    edit: &ev(0.1),
                    base: ORIGINAL,
                    checkpoint: true,
                    session: Some("t"),
                    user: None,
                    by: None,
                    resolves: None,
                },
                &[],
            )
            .unwrap();
        h.nodes[1].created = rfc3339(now_secs() - AMEND_WINDOW_S - 1);
        h.commit(
            &Commit {
                edit: &ev(0.2),
                base: &first.head,
                checkpoint: true,
                session: Some("t"),
                user: None,
                by: None,
                resolves: None,
            },
            &[],
        )
        .unwrap();
        assert_eq!(
            h.nodes.len(),
            3,
            "an afternoon of editing leaves a trail, not one step"
        );
    }

    fn now_secs() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
    }

    /// Sidecars written before history existed still open, with their edit as the first step after the original.
    #[test]
    fn a_sidecar_from_before_history_begins_with_its_edit() {
        let h = History::begin(&ev(0.7));
        assert_eq!(h.nodes.len(), 2);
        assert_eq!(h.nodes[1].kind, NodeKind::Imported);
        assert_eq!(h.edit_of(&h.head).unwrap(), ev(0.7));
        assert_eq!(
            History::begin(&EditParams::default()).nodes.len(),
            1,
            "an unedited photo is just the original"
        );
    }

    /// The editor opens a photo edited before 0.3.0, then saves with the head it was shown as its base. That
    /// history isn't stored until this first save, so it's rebuilt on each read and must name its nodes the
    /// same way every time.
    #[test]
    fn a_sidecar_from_before_history_takes_a_save_based_on_what_was_shown() {
        let tmp = tempfile::tempdir().unwrap();
        let roots = [tmp.path().canonicalize().unwrap()];
        let original = fixture(tmp.path(), "DSC_1.ARW");
        update(&original, &roots, |d| d.set_edit(&ev(0.7), "sha")).unwrap();

        let shown = SidecarDoc::load(&original).unwrap().history().head;
        assert_eq!(
            SidecarDoc::load(&original).unwrap().history().head,
            shown,
            "the same id on every read"
        );
        assert_ne!(shown, ORIGINAL);
        update(&original, &roots, |d| {
            d.commit(
                &Commit {
                    edit: &ev(1.2),
                    base: &shown,
                    checkpoint: false,
                    session: None,
                    user: None,
                    by: None,
                    resolves: None,
                },
                "sha",
            )?;
            Ok(())
        })
        .unwrap();

        let h = SidecarDoc::load(&original).unwrap().history();
        assert_eq!(
            h.nodes.len(),
            3,
            "the original, the edit from before history, the save"
        );
        assert_eq!(h.edit_of(&shown).unwrap(), ev(0.7));
        assert_eq!(h.edit_of(&h.head).unwrap(), ev(1.2));
    }

    #[test]
    fn pruning_keeps_the_head_labels_and_exports_exact() {
        let mut h = History::begin(&EditParams::default());
        let mut exported = Vec::new();
        let mut labelled = String::new();
        for i in 0..MAX_NODES + 40 {
            let base = h.head.clone();
            let e = ev(i as f64 / 100.0);
            let done = h
                .commit(
                    &Commit {
                        edit: &e,
                        base: &base,
                        checkpoint: false,
                        session: None,
                        user: None,
                        by: None,
                        resolves: None,
                    },
                    &exported,
                )
                .unwrap();
            if i == 5 {
                exported.push(h.node(&done.head).unwrap().etag.clone());
            }
            if i == 9 {
                labelled = done.head.clone();
                h.set_label(&done.head, Some("print".into())).unwrap();
            }
        }
        assert!(h.nodes.len() <= MAX_NODES);
        assert_eq!(
            h.edit_of(&h.head).unwrap(),
            ev((MAX_NODES + 39) as f64 / 100.0)
        );
        assert_eq!(h.edit_of(&labelled).unwrap(), ev(0.09));
        assert!(
            h.nodes.iter().any(|n| n.etag == exported[0]),
            "the exported version survives"
        );
        assert!(h.node(ORIGINAL).is_some());
        for n in &h.nodes {
            h.edit_of(&n.id).unwrap();
        }
    }

    #[test]
    fn an_unknown_base_is_refused() {
        let mut h = History::begin(&EditParams::default());
        let err = h
            .commit(
                &Commit {
                    edit: &ev(1.0),
                    base: "nope",
                    checkpoint: false,
                    session: None,
                    user: None,
                    by: None,
                    resolves: None,
                },
                &[],
            )
            .unwrap_err();
        assert!(matches!(
            err.downcast_ref::<SidecarError>(),
            Some(SidecarError::UnknownVersion { .. })
        ));
    }

    /// A virtual copy is another head in the same tree: saving to it moves only its head, `sc:Edit` stays the
    /// photo's own, the copy comes back from the file, and the photo's own saves go on beside it.
    #[test]
    fn a_virtual_copy_saves_beside_the_photo() {
        let tmp = tempfile::tempdir().unwrap();
        let roots = [tmp.path().canonicalize().unwrap()];
        let original = fixture(tmp.path(), "IMG_2.HEIC");
        let commit = |copy: Option<&str>, e: &EditParams| {
            let doc = SidecarDoc::load(&original).unwrap();
            let h = doc.history();
            let base = match copy {
                Some(id) => h.copy(id).unwrap().head.clone(),
                None => h.head.clone(),
            };
            let mut head = String::new();
            update(&original, &roots, |d| {
                head = d
                    .commit_to(
                        copy,
                        &Commit {
                            edit: e,
                            base: &base,
                            checkpoint: false,
                            session: None,
                            user: None,
                            by: None,
                            resolves: None,
                        },
                        "sha",
                    )?
                    .head;
                Ok(())
            })
            .unwrap();
            head
        };
        let own = commit(None, &ev(0.5));
        let mut copy = None;
        update(&original, &roots, |d| {
            copy = Some(d.add_copy("Black and white", None)?);
            Ok(())
        })
        .unwrap();
        let copy = copy.unwrap();
        assert!(
            copy.id.starts_with('c') && copy.id.len() == 7,
            "{}",
            copy.id
        );
        assert_eq!(
            copy.head, own,
            "a copy starts from the photo's current version"
        );

        let in_copy = commit(Some(&copy.id), &ev(-1.0));
        let doc = SidecarDoc::load(&original).unwrap();
        let h = doc.history();
        assert_eq!(h.head, own, "the photo's head stays");
        assert_eq!(h.copy(&copy.id).unwrap().head, in_copy);
        assert_eq!(
            h.node(&in_copy).unwrap().parent.as_deref(),
            Some(own.as_str()),
            "the copy's save branches from where it began"
        );
        assert_eq!(doc.edit(), ev(0.5), "sc:Edit is the photo's own edit");
        assert_eq!(doc.edit_for(Some(&copy.id)).unwrap(), ev(-1.0));
        assert_eq!(doc.etag_for(None).unwrap(), doc.etag());

        // The photo's own save goes on beside it.
        let later = commit(None, &ev(1.0));
        let h = SidecarDoc::load(&original).unwrap().history();
        assert_eq!(h.head, later);
        assert_eq!(h.copy(&copy.id).unwrap().head, in_copy);

        // Back to an older version in the copy, renamed, then removed: its versions stay.
        update(&original, &roots, |d| {
            d.checkout_to(Some(&copy.id), ORIGINAL, "sha")?;
            d.rename_copy(&copy.id, "Mono")
        })
        .unwrap();
        let doc = SidecarDoc::load(&original).unwrap();
        assert_eq!(doc.history().copy(&copy.id).unwrap().head, ORIGINAL);
        assert_eq!(doc.history().copy(&copy.id).unwrap().name, "Mono");
        assert_eq!(
            doc.edit(),
            ev(1.0),
            "a checkout in the copy leaves the photo's edit"
        );
        update(&original, &roots, |d| d.remove_copy(&copy.id)).unwrap();
        let h = SidecarDoc::load(&original).unwrap().history();
        assert!(h.copies.is_empty());
        assert!(
            h.node(&in_copy).is_some(),
            "the copy's versions stay in the tree"
        );
        assert!(
            SidecarDoc::load(&original)
                .unwrap()
                .edit_for(Some(&copy.id))
                .is_err()
        );
    }

    /// Pruning keeps every head: a copy's head is never squashed, however many saves the photo itself makes.
    #[test]
    fn pruning_keeps_a_virtual_copys_head() {
        let mut h = History::begin(&EditParams::default());
        let first = save(&mut h, &ev(0.01), ORIGINAL).head;
        let next = save(&mut h, &ev(0.02), &first).head;
        let c = h.add_copy("copy", &first).unwrap();
        let mut base = next;
        for i in 3..MAX_NODES + 40 {
            base = save(&mut h, &ev(i as f64 / 100.0), &base).head;
        }
        assert!(h.nodes.len() <= MAX_NODES);
        assert!(h.node(&first).is_some(), "the copy's head was squashed");
        assert_eq!(h.copy(&c.id).unwrap().head, first);
        assert_eq!(h.edit_of(&first).unwrap(), ev(0.01));
    }

    /// original → a → b, and a → c: two branches after a.
    fn branched() -> (History, [String; 3]) {
        let mut h = History::begin(&EditParams::default());
        let a = save(&mut h, &ev(0.5), ORIGINAL).head;
        let b = save(&mut h, &ev(1.0), &a).head;
        let c = save(&mut h, &ev(-1.0), &a).head;
        (h, [a, b, c])
    }

    /// Deleting after a node takes every branch below it, leaves what it holds as it was, and makes it current.
    #[test]
    fn deleting_after_a_node_takes_every_branch_below_it() {
        let (mut h, [a, b, c]) = branched();
        let d = save(&mut h, &ev(2.0), ORIGINAL).head;
        let ids = |h: &History| h.after(&a).iter().map(|n| n.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&h), [b.clone(), c.clone()]);
        let gone = h.delete_after(None, &a).unwrap();
        assert_eq!(gone.nodes, 2);
        assert_eq!(h.head, a);
        assert!(h.node(&b).is_none() && h.node(&c).is_none());
        assert_eq!(h.edit_of(&a).unwrap(), ev(0.5));
        assert_eq!(
            h.edit_of(&d).unwrap(),
            ev(2.0),
            "another branch is left alone"
        );
        assert!(ids(&h).is_empty());
        // Nothing after it: still checks it out.
        let gone = h.delete_after(None, &d).unwrap();
        assert_eq!((gone.nodes, h.head.as_str()), (0, d.as_str()));
    }

    /// The copies and snapshots inside the deleted part go with it; one at the node itself stays.
    #[test]
    fn deleting_takes_the_copies_and_labels_inside() {
        let (mut h, [a, b, c]) = branched();
        h.set_label(&c, Some("Before crop".into())).unwrap();
        h.set_label(&a, Some("Kept".into())).unwrap();
        let mono = h.add_copy("Mono", &b).unwrap();
        let at_a = h.add_copy("Warm", &a).unwrap();
        let gone = h.delete_after(None, &a).unwrap();
        assert_eq!(gone.copies, [mono]);
        assert_eq!(gone.labels, ["Before crop"]);
        assert_eq!(h.copies, [at_a]);
        assert_eq!(h.node(&a).unwrap().label.as_deref(), Some("Kept"));
    }

    /// From a virtual copy, the copy moves to the node; the photo's own head moves too when it was inside.
    #[test]
    fn deleting_from_a_copy_moves_the_photo_only_when_its_head_went() {
        let (mut h, [a, b, c]) = branched();
        let copy = h.add_copy("Mono", &b).unwrap();
        assert_eq!(h.head, c);
        let gone = h.delete_after(Some(&copy.id), &a).unwrap();
        assert!(gone.photo_moved && gone.copies.is_empty());
        assert_eq!(
            (h.head.as_str(), h.copy(&copy.id).unwrap().head.as_str()),
            (a.as_str(), a.as_str())
        );

        let (mut h, [a, b, _]) = branched();
        let copy = h.add_copy("Mono", &b).unwrap();
        let photo = save(&mut h, &ev(3.0), ORIGINAL).head;
        let gone = h.delete_after(Some(&copy.id), &a).unwrap();
        assert!(!gone.photo_moved);
        assert_eq!(h.head, photo);
        assert_eq!(h.copy(&copy.id).unwrap().head, a);
        assert!(h.delete_after(Some("c000000"), &a).is_err());
        assert!(h.delete_after(None, "nope").is_err());
    }

    /// After the original, through the file: the reset. One untouched version, `sc:Edit` back to the defaults,
    /// the export record kept, and no copy left naming a version that is gone — copies are in every build's
    /// history, so this holds without the `copies` module too.
    #[test]
    fn deleting_after_the_original_resets_the_photo() {
        let tmp = tempfile::tempdir().unwrap();
        let roots = [tmp.path().canonicalize().unwrap()];
        let original = fixture(tmp.path(), "IMG_3.HEIC");
        // A sidecar from before history: its edit is the imported node.
        update(&original, &roots, |d| d.set_edit(&ev(0.75), "sha")).unwrap();
        let commit = |e: &EditParams| {
            let base = SidecarDoc::load(&original).unwrap().history().head;
            update(&original, &roots, |d| {
                d.commit(
                    &Commit {
                        edit: e,
                        base: &base,
                        checkpoint: false,
                        session: None,
                        user: None,
                        by: None,
                        resolves: None,
                    },
                    "sha",
                )
                .map(|_| ())
            })
            .unwrap();
        };
        commit(&ev(1.0));
        update(&original, &roots, |d| {
            d.record_export(serde_json::json!({ "editEtag": "e1", "file": "x.jpg" }));
            d.add_copy("Mono", None).map(|_| ())
        })
        .unwrap();
        commit(&ev(2.0));
        assert_eq!(
            SidecarDoc::load(&original).unwrap().history().nodes.len(),
            4
        );

        let mut gone = Deleted::default();
        update(&original, &roots, |d| {
            gone = d.delete_after_to(None, ORIGINAL, "sha")?;
            Ok(())
        })
        .unwrap();
        assert_eq!((gone.nodes, gone.copies.len()), (3, 1));
        let doc = SidecarDoc::load(&original).unwrap();
        let h = doc.history();
        assert_eq!(h.nodes.len(), 1);
        assert_eq!(h.head, ORIGINAL);
        assert!(h.copies.is_empty());
        assert_eq!(doc.edit(), EditParams::default());
        assert_eq!(doc.exported_etags(), ["e1"], "the export record stays");
    }
}

/// Saving writes the edit as it is now: a field this version knows and leaves out (at its default) is gone
/// from the file, however the last save had it, while what a newer Tonalité wrote — a field this version doesn't
/// know, at the top or inside one it does — is carried along.
#[test]
fn saving_drops_known_fields_left_out_and_keeps_unknown_ones() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = [tmp.path().canonicalize().unwrap()];
    let original = fixture(tmp.path(), "DSC_9.NEF");
    let shaped = EditParams {
        geometry: Some(tonality_color::geometry::Geometry {
            angle: 3.0,
            ..Default::default()
        }),
        masks: vec![tonality_color::params::MaskAdjustment {
            mask: "subject".into(),
            exposure: 1.0,
            ..Default::default()
        }],
        ..Default::default()
    };
    update(&original, &roots, |d| {
        d.set_edit(&shaped, "x")?;
        let stored = d.sidecar["edit"].as_object_mut().unwrap();
        stored.insert("fromTheFuture".into(), serde_json::json!({ "strength": 7 }));
        stored["tone"]
            .as_object_mut()
            .unwrap()
            .insert("knee".into(), serde_json::json!(0.25));
        Ok(())
    })
    .unwrap();
    update(&original, &roots, |d| {
        d.set_edit(&EditParams::default(), "x")
    })
    .unwrap();
    let doc = SidecarDoc::load(&original).unwrap();
    let stored = &doc.sidecar["edit"];
    assert!(
        stored.get("geometry").is_none() && stored.get("masks").is_none(),
        "{stored}"
    );
    assert_eq!(stored["fromTheFuture"]["strength"], 7);
    assert_eq!(stored["tone"]["knee"], 0.25);
    assert_eq!(doc.edit(), EditParams::default());
}

/// Saturation and Highlights/Shadows are written only when set: setting them back to 0 must reach the file and
/// the history, not leave the last value standing.
#[test]
fn settings_left_out_at_zero_are_turned_off_in_the_file_and_the_history() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = [tmp.path().canonicalize().unwrap()];
    let original = fixture(tmp.path(), "DSC_10.NEF");
    let mut set = EditParams {
        saturation: 15.0,
        ..Default::default()
    };
    set.tone.highlights = -30.0;
    set.tone.shadows = 20.0;
    let mut heads = Vec::new();
    for e in [&set, &EditParams::default()] {
        let base = SidecarDoc::load(&original).unwrap().history().head;
        update(&original, &roots, |d| {
            heads.push(
                d.commit(
                    &Commit {
                        edit: e,
                        base: &base,
                        checkpoint: false,
                        session: None,
                        user: None,
                        by: None,
                        resolves: None,
                    },
                    "sha",
                )?
                .head,
            );
            Ok(())
        })
        .unwrap();
    }
    let doc = SidecarDoc::load(&original).unwrap();
    assert_eq!(doc.edit(), EditParams::default(), "{}", doc.sidecar["edit"]);
    let h = doc.history();
    assert_eq!(h.edit_of(&heads[0]).unwrap(), set);
    assert_eq!(h.edit_of(&heads[1]).unwrap(), EditParams::default());
}

use crate::history::ORIGINAL;

/// The original is the absence of an edit, so it is this file as Tonalité renders it today: a history begun by
/// an older Tonalité must not hand back *its* defaults as though someone had chosen them.
#[test]
fn the_original_is_todays_rendering_however_old_the_history_is() {
    let mut as_json = serde_json::to_value(History::begin(&EditParams::default())).unwrap();
    let root = &mut as_json["nodes"][0]["delta"];
    root["processVersion"] = serde_json::json!(2);
    // A white point an older version wrote into every root.
    root["tone"]["whiteEv"] = serde_json::json!(4.0);
    let old: History = serde_json::from_value(as_json).unwrap();

    assert_eq!(
        old.version_of(ORIGINAL).unwrap(),
        EditParams::default(),
        "the original is this file as Tonalité renders it today, whatever the history was begun under"
    );
}

/// A version saved under an older process version keeps its values and that process version, which is what
/// renders it as it was where a later version changed the picture (docs/DESIGN.md, "Process version"). Nothing
/// is migrated.
#[test]
fn an_older_version_keeps_its_values_and_its_process_version() {
    let mut edit = EditParams::default();
    edit.exposure.ev = 0.7;
    let mut as_json = serde_json::to_value(History::begin(&edit)).unwrap();
    as_json["nodes"][0]["delta"]["processVersion"] = serde_json::json!(4);
    let old: History = serde_json::from_value(as_json).unwrap();
    let head = old.nodes.last().unwrap().id.clone();
    let back = old.version_of(&head).unwrap();
    assert_eq!(back.process_version, 4);
    assert_eq!(
        EditParams {
            process_version: edit.process_version,
            ..back
        },
        edit
    );
}

/// A sidecar's edit comes back under the process version it was saved under; a photo never edited is at the
/// current one.
#[test]
fn a_stored_edit_keeps_its_process_version() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = [tmp.path().canonicalize().unwrap()];
    let original = fixture(tmp.path(), "DSC_3.NEF");
    assert_eq!(
        SidecarDoc::load(&original).unwrap().edit().process_version,
        PROCESS_VERSION
    );
    let old = EditParams {
        process_version: 11,
        ..Default::default()
    };
    update(&original, &roots, |d| d.set_edit(&old, "x")).unwrap();
    assert_eq!(SidecarDoc::load(&original).unwrap().edit(), old);
}
