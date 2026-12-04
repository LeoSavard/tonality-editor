// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! `tonality-ml check` from start to end, on a cache of its own: the kernels a start keeps are what the next one
//! compiles. Needs a GPU and the weights (`TONALITY_ML_MODELS`, or `target/ml-models`); skipped without them.
//! Three small models, so it takes a minute and not ten.

use std::path::{Path, PathBuf};
use std::process::Command;

#[test]
fn finds_the_kernels_it_kept_sound() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let models = std::env::var_os("TONALITY_ML_MODELS")
        .map(PathBuf::from)
        .unwrap_or(root.join("target/ml-models"));
    if !models.join("yunet.bpk").is_file() {
        return eprintln!("skipped: no weights in {}", models.display());
    }
    let cache = std::env::temp_dir().join(format!("tonality-ml-check-test-{}", std::process::id()));
    let check = |only: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tonality-ml"));
        command.arg("--models").arg(&models);
        command.arg("--cache").arg(&cache).arg("check");
        for model in only {
            command.args(["--model", model]);
        }
        let out = command.output().expect("starting tonality-ml");
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let small = ["yunet", "multiclass", "depth"];
    // Twice: the first time the cache is new and both halves compile; the second, the first half runs on what was
    // kept, which is the case the check is for.
    for round in 1..=2 {
        let (ok, said, errors) = check(&small);
        assert!(ok, "round {round}:\n{said}\n{errors}");
        for model in small {
            assert!(
                said.contains(&format!(
                    "{model}: what kernels compiled now give, to the bit"
                )),
                "round {round}, {model}:\n{said}\n{errors}"
            );
        }
        assert!(
            said.contains("3 right, none wrong"),
            "round {round}:\n{said}"
        );
        // Only a cache whose kernels aren't this program's gets the note that a second check says more.
        assert_eq!(
            errors.contains("aren't this program's"),
            round == 1,
            "round {round}:\n{errors}"
        );
    }
    // Nothing to check is a failure, not a pass.
    let (ok, said, errors) = check(&["no-such-model"]);
    assert!(
        !ok && errors.contains("nothing was checked"),
        "{said}\n{errors}"
    );
    let _ = std::fs::remove_dir_all(&cache);
}
