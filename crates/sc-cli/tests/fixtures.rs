// SPDX-License-Identifier: MIT
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

/// Fixture crates share a `target/` directory. Keep analyzes serialized.
static FIXTURE_LOCK: Mutex<()> = Mutex::new(());

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn analyze(args: &[&str]) -> (i32, serde_json::Value, String, String) {
    let _guard = FIXTURE_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    let output = Command::new(env!("CARGO_BIN_EXE_sc"))
        .current_dir(workspace())
        .arg("analyze")
        .args(args)
        .output()
        .expect("spawn sc");
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    let code = output.status.code().unwrap_or(101);
    let value = serde_json::from_str(&stdout).unwrap_or_else(|err| {
        panic!("stdout was not JSON ({err})\nstdout:\n{stdout}\nstderr:\n{stderr}");
    });
    (code, value, stdout, stderr)
}

fn rules(card: &serde_json::Value) -> Vec<&str> {
    card["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|finding| finding["rule"].as_str())
        .collect()
}

#[test]
fn generated_reports_do_not_mark_a_checkout_dirty_and_real_changes_are_named() {
    let root = std::env::temp_dir().join(format!("sc-git-reports-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(args)
            .output()
            .expect("run git");
        assert!(output.status.success(), "git {args:?}: {output:?}");
    };
    git(&["init", "-q"]);
    std::fs::write(root.join("README.md"), "clean checkout\n").unwrap();
    git(&["add", "README.md"]);
    git(&[
        "-c",
        "user.name=Scorecard test",
        "-c",
        "user.email=sc-test@example.com",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "clean",
    ]);

    let run = || {
        Command::new(env!("CARGO_BIN_EXE_sc"))
            .current_dir(&root)
            .args(["analyze", ".", "--format", "all", "--out", "scorecard.html"])
            .output()
            .expect("run sc")
    };
    let read_card = || {
        serde_json::from_str::<serde_json::Value>(
            &std::fs::read_to_string(root.join("scorecard.json")).expect("scorecard.json written"),
        )
        .expect("scorecard JSON parses")
    };

    let first = run();
    assert_short_summary(&String::from_utf8_lossy(&first.stdout), "scorecard.html");
    let first_card = read_card();
    assert_eq!(first_card["git"]["dirty"], false);
    assert!(first_card["git"]["dirty_paths"].is_null());

    let second = run();
    let second_stdout = String::from_utf8_lossy(&second.stdout).to_string();
    assert_short_summary(&second_stdout, "scorecard.html");
    let second_card = read_card();
    assert_eq!(second_card["git"]["dirty"], false, "{second_stdout}");
    assert!(second_card["git"]["dirty_paths"].is_null());

    std::fs::write(root.join("README.md"), "a real source change\n").unwrap();
    let dirty = run();
    let stdout = String::from_utf8_lossy(&dirty.stdout).to_string();
    assert_short_summary(&stdout, "scorecard.html");
    let dirty_card = read_card();
    assert_eq!(dirty_card["git"]["dirty"], true);
    assert_eq!(
        dirty_card["git"]["dirty_paths"],
        serde_json::json!(["README.md"])
    );
    assert!(stdout.contains("changed paths: README.md"), "{stdout}");
    let markdown = std::fs::read_to_string(root.join("scorecard.md")).unwrap();
    assert!(
        markdown.contains("**Changed paths:** README.md"),
        "{markdown}"
    );
    let html = std::fs::read_to_string(root.join("scorecard.html")).unwrap();
    assert!(html.contains("changed: README.md"), "{html}");

    let pretty = Command::new(env!("CARGO_BIN_EXE_sc"))
        .current_dir(&root)
        .args(["analyze", ".", "--format", "pretty", "--out", "report.txt"])
        .output()
        .expect("run sc in pretty format");
    assert!(
        String::from_utf8_lossy(&pretty.stdout).contains("changed paths: README.md"),
        "{}",
        String::from_utf8_lossy(&pretty.stdout)
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn generated_reports_do_not_mark_a_subdirectory_checkout_dirty() {
    let _guard = FIXTURE_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    let repo = std::env::temp_dir().join(format!("sc-subdir-git-reports-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&repo);
    let project = repo.join("sub");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(
        project.join("Cargo.toml"),
        "[package]\nname = \"subproject\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        project.join("Cargo.lock"),
        "# This file is automatically @generated by Cargo.\n# It is not intended for manual editing.\nversion = 4\n\n[[package]]\nname = \"subproject\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(project.join(".gitignore"), "/target/\n").unwrap();
    std::fs::write(project.join("README.md"), "clean checkout\n").unwrap();
    std::fs::write(project.join("src/lib.rs"), "pub fn value() -> u8 { 1 }\n").unwrap();

    let git = |args: &[&str]| {
        let output = Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(args)
            .output()
            .expect("run git");
        assert!(output.status.success(), "git {args:?}: {output:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&[
        "-c",
        "user.name=Scorecard test",
        "-c",
        "user.email=sc-test@example.com",
        "commit",
        "-q",
        "-m",
        "clean",
    ]);

    let run = || {
        Command::new(env!("CARGO_BIN_EXE_sc"))
            .current_dir(&project)
            .args([
                "analyze",
                ".",
                "--format",
                "all",
                "--out",
                "rep.json",
                "--budget-seconds",
                "600",
            ])
            .output()
            .expect("run sc")
    };
    let read_card = || {
        serde_json::from_str::<serde_json::Value>(
            &std::fs::read_to_string(project.join("rep.json")).expect("rep.json written"),
        )
        .expect("scorecard JSON parses")
    };

    let first = run();
    assert_short_summary(&String::from_utf8_lossy(&first.stdout), "rep.json");
    assert_eq!(read_card()["git"]["dirty"], false);

    let second = run();
    let second_stdout = String::from_utf8_lossy(&second.stdout).to_string();
    assert_short_summary(&second_stdout, "rep.json");
    let second_card = read_card();
    assert_eq!(second_card["git"]["dirty"], false, "{second_stdout}");
    assert!(second_card["git"]["dirty_paths"].is_null());

    std::fs::write(project.join("README.md"), "a real source change\n").unwrap();
    let dirty = run();
    assert_short_summary(&String::from_utf8_lossy(&dirty.stdout), "rep.json");
    let dirty_card = read_card();
    assert_eq!(dirty_card["git"]["dirty"], true);
    assert_eq!(
        dirty_card["git"]["dirty_paths"],
        serde_json::json!(["sub/README.md"])
    );

    let _ = std::fs::remove_dir_all(&repo);
}

#[test]
fn failing_test_fixture_exits_1_with_a_test_finding() {
    let (code, card, _, stderr) = analyze(&["testdata/failing_test"]);
    assert_eq!(code, 1, "stderr={stderr}\ncard={card}");
    assert_eq!(card["verdict"], "fail");
    let finding = card["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|finding| finding["rule"] == "test.failed")
        .unwrap_or_else(|| panic!("no test finding\n{card}"));
    assert!(finding["file"].as_str().unwrap().ends_with("src/lib.rs"));
    assert!(finding["symbol"].as_str().unwrap().contains("it_adds"));
    assert!(finding["span"].is_object());
    assert_eq!(finding["disposition"], "fix");
    assert!(card["runs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|run| run["engine"] == "tests"));
    assert!(card["gates"]
        .as_array()
        .unwrap()
        .iter()
        .any(|gate| gate["id"] == "tests" && gate["pass"] == false));
    assert!(card["gates"]
        .as_array()
        .unwrap()
        .iter()
        .any(|gate| gate["id"] == "types" && gate["pass"] == true));
}

fn analyze_in(dir: &std::path::Path, args: &[&str]) -> (i32, String, String) {
    let _guard = FIXTURE_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    let output = Command::new(env!("CARGO_BIN_EXE_sc"))
        .current_dir(dir)
        .arg("analyze")
        .args(args)
        .output()
        .expect("spawn sc");
    let code = output.status.code().unwrap_or(101);
    (
        code,
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

fn git_here(dir: &std::path::Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "sc")
        .env("GIT_AUTHOR_EMAIL", "sc@example.com")
        .env("GIT_COMMITTER_NAME", "sc")
        .env("GIT_COMMITTER_EMAIL", "sc@example.com")
        .status()
        .expect("spawn git");
    assert!(status.success(), "{args:?}");
}

const SINGLE_COMMIT_LIB: &str = "// SPDX-License-Identifier: MIT\npub fn classify(n: i32, flag: bool, mode: u8) -> &'static str {\n    if n < 0 {\n        return \"neg\";\n    }\n    if n == 0 {\n        return \"zero\";\n    }\n    if flag && n > 100 {\n        return \"bigflag\";\n    }\n    if flag || n > 50 {\n        return \"mid\";\n    }\n    match mode {\n        0 => \"a\",\n        1 => \"b\",\n        2 => \"c\",\n        _ => \"d\",\n    }\n}\n";

fn single_commit_crate(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[workspace]\n\n[package]\nname = \"single_commit\"\nversion = \"0.1.0\"\nedition = \"2021\"\npublish = false\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/lib.rs"), SINGLE_COMMIT_LIB).unwrap();
    git_here(&dir, &["init"]);
    git_here(&dir, &["add", "Cargo.toml", "src/lib.rs"]);
    git_here(&dir, &["commit", "-m", "single"]);
    // A feature branch like CI's depth-1 checkout, so main/master do not
    // resolve and AUTO has genuinely nothing to fall back to.
    git_here(&dir, &["branch", "-m", "feat"]);
    dir
}

#[test]
fn diff_without_base_exits_2_in_a_single_commit_checkout() {
    let dir = single_commit_crate("diff-base-e2e");
    let (code, stdout, stderr) = analyze_in(&dir, &[".", "--diff", "--budget-seconds", "300"]);
    let combined = format!("{stdout}\n{stderr}");
    assert_eq!(code, 2, "single-commit --diff must fail loudly\n{combined}");
    assert!(
        combined.contains("--diff BASE"),
        "the error must name the fix\n{combined}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn explicit_diff_head_still_scores_uncommitted_changes() {
    let dir = std::env::temp_dir().join(format!("sc-diff-head-guard-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[workspace]\n\n[package]\nname = \"diff_head_guard\"\nversion = \"0.1.0\"\nedition = \"2021\"\npublish = false\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/lib.rs"), "pub fn old() -> i32 { 1 }\n").unwrap();
    git_here(&dir, &["init"]);
    git_here(&dir, &["add", "Cargo.toml", "src/lib.rs"]);
    git_here(&dir, &["commit", "-m", "old"]);
    std::fs::write(
        dir.join("src/lib.rs"),
        "pub fn old() -> i32 { 1 }\npub fn added() -> i32 { 2 }\n",
    )
    .unwrap();
    let (code, stdout, stderr) =
        analyze_in(&dir, &[".", "--diff", "HEAD", "--budget-seconds", "300"]);
    let combined = format!("{stdout}\n{stderr}");
    assert_eq!(
        code, 0,
        "explicit --diff HEAD must keep scoring\n{combined}"
    );
    assert!(
        !combined.contains("cannot resolve a diff base"),
        "explicit HEAD must not hit the AUTO error\n{combined}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn crap_untested_exits_1() {
    let (code, card, _, stderr) = analyze(&["testdata/crap_untested"]);
    assert_eq!(code, 1, "stderr={stderr}\ncard={card}");
    assert_eq!(card["verdict"], "fail");
    let finding = card["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|finding| finding["rule"] == "crap.over_threshold")
        .unwrap_or_else(|| panic!("missing crap finding\n{card}"));
    assert_eq!(finding["id"], "crap:src/lib.rs:classify");
    assert_eq!(finding["engine"], "crap");
    assert_eq!(finding["symbol"], "classify");
    assert!(finding["evidence"]["crap"].as_f64().unwrap() > 30.0);
    assert!(finding["evidence"]["cc"].as_u64().unwrap() >= 6);
    assert!(!card["crap"]["worst"].as_array().unwrap().is_empty());
    assert!(card["metrics"]["crap_over_threshold"].as_u64().unwrap() >= 1);
    assert_eq!(card["crap"]["threshold"], 30);
}

#[test]
fn crap_tested_exits_0() {
    let (code, card, _, stderr) = analyze(&["testdata/crap_tested"]);
    assert_eq!(code, 0, "stderr={stderr}\ncard={card}");
    assert_eq!(card["verdict"], "pass");
    assert!(
        !rules(&card).contains(&"crap.over_threshold"),
        "covered fixture still over threshold\n{card}"
    );
    let ran = card["engines_run"].as_array().unwrap();
    assert!(ran.iter().any(|engine| engine == "coverage"), "{card}");
    assert!(ran.iter().any(|engine| engine == "crap"), "{card}");
}

#[test]
fn workspace_src_is_scored_from_member_crates() {
    let (code, card, _, stderr) = analyze(&["testdata/workspace_src", "--budget-seconds", "120"]);
    assert_eq!(code, 0, "stderr={stderr}\ncard={card}");
    let paths: Vec<&str> = card["scope"]["paths"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|path| path.as_str())
        .collect();
    assert!(
        paths
            .iter()
            .any(|path| path.ends_with("crates/left/src/lib.rs")),
        "{paths:?}"
    );
    assert!(
        paths
            .iter()
            .any(|path| path.ends_with("crates/right/src/lib.rs")),
        "{paths:?}"
    );
    assert!(
        card["crap"]["worst"].as_array().unwrap().len() >= 2,
        "{card}"
    );
    assert!(
        card["metrics"]["crap_max"].as_f64().unwrap() > 0.0,
        "{card}"
    );
}

#[test]
fn good_crate_passes_and_has_the_scorecard_shape() {
    let out = std::env::temp_dir().join(format!("sc-good-{}.json", std::process::id()));
    let out_s = out.to_string_lossy().to_string();
    let (code, stdout, stderr) = analyze_raw(&[
        "testdata/good_crate",
        "--budget-seconds",
        "120",
        "--out",
        &out_s,
    ]);
    let written = std::fs::read_to_string(&out).unwrap();
    let card: serde_json::Value = serde_json::from_str(&written).unwrap_or_else(|err| {
        panic!("written report was not JSON ({err})\n{written}\nstdout:\n{stdout}");
    });
    assert_eq!(code, 0, "stderr={stderr}\ncard={card}");
    assert_eq!(card["verdict"], "pass");
    assert_eq!(card["version"], "0.1");
    assert_eq!(card["scope"]["mode"], "tree");
    for key in [
        "version",
        "id",
        "repo",
        "pack",
        "test_selection",
        "git",
        "scope",
        "verdict",
        "engines_run",
        "engines_skipped",
        "scores",
        "gates",
        "metrics",
        "crap",
        "mutation",
        "findings",
        "spec",
        "runs",
    ] {
        assert!(card.get(key).is_some(), "missing {key}");
    }
    assert_eq!(card["mutation"]["status"], "skipped");
    assert!(card["mutation"]["score"].is_null());
    assert!(card["spec"]["gaps"].as_array().unwrap().is_empty());
    assert_eq!(card["metrics"]["hallucinated_imports"], 0);
    assert_eq!(card["metrics"]["undeclared_dependencies"], 0);
    let skipped = card["engines_skipped"].as_array().unwrap();
    assert!(skipped.iter().any(|engine| engine == "llm"));
    assert!(skipped.iter().any(|engine| engine == "mutation"));
    for score in ["correctness", "efficiency", "maintainability", "security"] {
        let value = card["scores"][score].as_f64().unwrap();
        assert!((0.0..=1.0).contains(&value), "{score}={value}");
    }
    assert!(rules(&card)
        .iter()
        .all(|rule| *rule != "compile.error" && *rule != "test.failed"));
    assert!(written.trim_start().starts_with('{'));
    assert_short_summary(&stdout, &out_s);
    assert_ne!(written.trim(), stdout.trim());
    let _ = std::fs::remove_file(&out);
}

#[test]
fn high_threshold_config_lets_crap_untested_pass() {
    let cfg = std::env::temp_dir().join(format!("sc-threshold-{}.toml", std::process::id()));
    std::fs::write(
        &cfg,
        "[gates]\nfail_on = [\"types\", \"tests\", \"crap\"]\ncrap_threshold = 10000\n",
    )
    .unwrap();
    let (code, card, _, stderr) =
        analyze(&["testdata/crap_untested", "--config", cfg.to_str().unwrap()]);
    assert_eq!(code, 0, "stderr={stderr}\ncard={card}");
    assert_eq!(card["verdict"], "pass");
    assert_eq!(card["crap"]["threshold"], 10000);
    assert!(!rules(&card).contains(&"crap.over_threshold"));
    let _ = std::fs::remove_file(&cfg);
}

#[test]
fn markdown_format_exits_0_on_good_crate() {
    let _guard = FIXTURE_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    let output = Command::new(env!("CARGO_BIN_EXE_sc"))
        .current_dir(workspace())
        .args(["analyze", "testdata/good_crate", "--format", "md"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr={stderr}\nstdout={stdout}"
    );
    assert!(stdout.contains("**Verdict:** pass"), "{stdout}");
    assert!(stdout.contains("Worst CRAP"), "{stdout}");
}

#[test]
fn fake_dep_warns_on_hallucinated_import() {
    let (code, card, _, stderr) = analyze(&["testdata/fake_dep"]);
    assert_eq!(code, 0, "stderr={stderr}\ncard={card}");
    assert_eq!(card["verdict"], "pass");
    let finding = card["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|finding| finding["rule"] == "sca.undeclared_dependency")
        .expect("advisory dependency finding");
    assert_eq!(finding["severity"], "warning");
    assert_eq!(finding["disposition"], "ask");
    let message = finding["message"].as_str().unwrap();
    assert!(message.starts_with("Advisory:"), "{message}");
    assert!(!message.contains("Strongly"), "{message}");
    let reason = card["gates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|gate| gate["id"] == "sca")
        .unwrap();
    assert_eq!(reason["enforced"], false);
    assert_eq!(reason["pass"], false);
    let reason = reason["reason"].as_str().unwrap();
    assert!(reason.contains("undeclared"), "{reason}");
    assert!(reason.contains("advisory"), "{reason}");
    assert!(card["metrics"]["undeclared_dependencies"].as_u64().unwrap() >= 1);
    assert_eq!(card["metrics"]["hallucinated_imports"], 0);
}

#[test]
fn advisory_sca_findings_reduce_security_score_proportionally() {
    let (code, card, _, stderr) = analyze(&["testdata/fake_dep_many"]);
    assert_eq!(code, 0, "stderr={stderr}\ncard={card}");
    let sca_count = card["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|finding| finding["rule"] == "sca.undeclared_dependency")
        .count();
    assert_eq!(sca_count, 16, "{card}");
    let security = card["scores"]["security"].as_f64().unwrap();
    assert!(
        (security - 0.84).abs() < 1e-9,
        "security={security}\n{card}"
    );
}

#[test]
fn partial_python_coverage_keeps_measured_crap() {
    let (_code, card, _, _stderr) = analyze(&["testdata/python_cov_partial"]);
    let rules = rules(&card);
    assert!(
        rules.contains(&"coverage.missing"),
        "expected a coverage.missing finding\n{card}"
    );
    let crap = card["gates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|gate| gate["id"] == "crap")
        .expect("crap gate");
    assert_eq!(crap["pass"], false);
    if rules.contains(&"crap.over_threshold") {
        assert_eq!(crap["enforced"], true, "{card}");
        assert!(
            !card["crap"]["worst"].as_array().unwrap().is_empty(),
            "worst CRAP must keep measured rows\n{card}"
        );
        assert!(
            card["metrics"]["crap_max"].as_f64().unwrap() > 0.0,
            "crap_max must not drop to 0 when measured rows exist\n{card}"
        );
        let reason = crap["reason"].as_str().unwrap_or("");
        assert!(
            reason.contains("not scored") || reason.contains("no coverage record"),
            "reason={reason}\n{card}"
        );
    } else {
        // Hosts without pytest never collect a coverage report, so there are no
        // measured rows to keep. The gate must stay advisory and not invent zeros
        // from assumed coverage.
        assert_eq!(crap["enforced"], false, "{card}");
        assert!(
            card["crap"]["worst"].as_array().unwrap().is_empty(),
            "{card}"
        );
        assert_eq!(card["metrics"]["crap_over_threshold"], 0);
        let reason = crap["reason"].as_str().unwrap_or("");
        assert!(
            reason.contains("no coverage record") || reason.contains("not measured"),
            "reason={reason}\n{card}"
        );
    }
}

#[test]
fn local_mod_pub_use_is_not_hallucinated() {
    let (code, card, _, stderr) = analyze(&["testdata/local_mod"]);
    assert_eq!(code, 0, "stderr={stderr}\ncard={card}");
    let dependency: Vec<_> = card["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|finding| {
            finding["rule"] == "sca.hallucinated_import"
                || finding["rule"] == "sca.undeclared_dependency"
        })
        .collect();
    assert!(dependency.is_empty(), "{dependency:?}");
    assert_eq!(card["metrics"]["hallucinated_imports"].as_u64().unwrap(), 0);
    assert_eq!(
        card["metrics"]["undeclared_dependencies"].as_u64().unwrap(),
        0
    );
}

#[test]
fn python_local_imports_are_not_dependency_findings() {
    let (code, card, _, stderr) = analyze(&["testdata/py_local_import"]);
    let dependency: Vec<_> = rules(&card)
        .into_iter()
        .filter(|rule| rule.starts_with("sca."))
        .collect();
    assert!(
        dependency.is_empty(),
        "{dependency:?}\nstderr={stderr}\n{card}"
    );
    assert_eq!(card["metrics"]["hallucinated_imports"], 0);
    assert_eq!(card["metrics"]["undeclared_dependencies"], 0);
    assert!(card["gates"]
        .as_array()
        .unwrap()
        .iter()
        .any(|gate| { gate["id"] == "sca" && gate["pass"] == true && gate["enforced"] == false }));
    // The scorecard job does not install Ruff. A missing linter fails `lint`
    // and must not look like a dependency miss. When lint ran, the tree passes.
    let lint_missing = rules(&card).contains(&"engine.unavailable");
    if !lint_missing {
        assert_eq!(code, 0, "stderr={stderr}\n{card}");
    }
}

#[test]
fn secret_token_fails_the_secrets_gate() {
    let (code, card, _, stderr) = analyze(&["testdata/secret_token"]);
    assert_eq!(code, 1, "stderr={stderr}\ncard={card}");
    assert!(rules(&card).contains(&"secrets.github_token"), "{card}");
    assert!(card["gates"]
        .as_array()
        .unwrap()
        .iter()
        .any(|gate| gate["id"] == "secrets" && gate["pass"] == false));
}

#[test]
fn paths_file_limits_scope() {
    let list = std::env::temp_dir().join(format!("sc-paths-{}.txt", std::process::id()));
    std::fs::write(&list, "src/lib.rs\n").unwrap();
    let (code, card, _, stderr) =
        analyze(&["testdata/good_crate", "--paths", list.to_str().unwrap()]);
    assert_eq!(code, 0, "stderr={stderr}\ncard={card}");
    assert_eq!(card["scope"]["mode"], "paths");
    let _ = std::fs::remove_file(&list);
}

#[test]
fn pack_contract_passes_clean_trees_and_fails_secrets() {
    let passes = [
        "testdata/node_pack",
        "testdata/python_pack",
        "testdata/bash_pack",
        "testdata/go_pack",
        "testdata/java_pack",
        "testdata/csharp_pack",
        "testdata/php_pack",
        "testdata/cpp_pack",
        "testdata/web_site",
    ];
    for path in passes {
        let (code, card, _, stderr) = analyze(&[path]);
        assert_eq!(code, 0, "{path} stderr={stderr}\ncard={card}");
        assert_eq!(card["verdict"], "pass", "{path}");
        assert_eq!(card["test_selection"], "full-suite", "{path}");
        let crap_gate = card["gates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|gate| gate["id"] == "crap")
            .unwrap_or_else(|| panic!("{path} has no CRAP gate: {card}"));
        let coverage_missing = rules(&card)
            .iter()
            .any(|rule| matches!(*rule, "coverage.missing" | "coverage.unmatched"));
        if coverage_missing {
            assert_eq!(crap_gate["enforced"], false, "{path} {card}");
            assert_eq!(crap_gate["pass"], false, "{path} {card}");
        } else {
            assert_eq!(crap_gate["enforced"], true, "{path} {card}");
            assert_eq!(crap_gate["pass"], true, "{path} {card}");
        }
    }
    let (code, card, _, stderr) = analyze(&["testdata/command_pack", "--pack", "command"]);
    assert_eq!(code, 0, "stderr={stderr}\ncard={card}");
    assert_eq!(card["pack"], "command");

    let fails = [
        "testdata/node_pack_fail",
        "testdata/python_pack_fail",
        "testdata/bash_pack_fail",
        "testdata/go_pack_fail",
        "testdata/java_pack_fail",
        "testdata/csharp_pack_fail",
        "testdata/php_pack_fail",
        "testdata/cpp_pack_fail",
        "testdata/web_site_bad",
    ];
    for path in fails {
        let (code, card, _, stderr) = analyze(&[path]);
        assert_eq!(code, 1, "{path} stderr={stderr}\ncard={card}");
        assert!(
            rules(&card).iter().any(|rule| rule.starts_with("secrets.")),
            "{path} {card}"
        );
    }
    let (code, card, _, stderr) = analyze(&["testdata/command_pack_fail", "--pack", "command"]);
    assert_eq!(code, 1, "stderr={stderr}\ncard={card}");
    assert!(rules(&card).iter().any(|rule| rule.starts_with("secrets.")));
}

#[test]
fn coverage_missing_does_not_blame_tests_that_never_ran() {
    for path in [
        "testdata/node_pack_fail",
        "testdata/python_pack_fail",
        "testdata/go_pack_fail",
    ] {
        let (_code, card, _, stderr) = analyze(&[path]);
        let skipped = card["engines_skipped"].as_array().unwrap();
        let tests_skipped = skipped.iter().any(|engine| engine == "tests");
        if !tests_skipped {
            // Host has the toolchain (e.g. go); this fixture cannot probe the skip path.
            continue;
        }
        let messages: Vec<String> = card["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|finding| finding["rule"] == "coverage.missing")
            .filter_map(|finding| finding["message"].as_str().map(str::to_string))
            .collect();
        assert!(
            !messages.is_empty(),
            "{path} expected coverage.missing when tests never ran, stderr={stderr}, card={card}"
        );
        for message in &messages {
            assert!(
                !message.contains("tests gate failed"),
                "{path} blamed tests that never ran: {message}"
            );
            assert!(
                !message.contains("tests did not pass"),
                "{path} claimed tests ran: {message}"
            );
        }
        for finding in card["findings"].as_array().unwrap() {
            if finding["rule"] != "coverage.missing" {
                continue;
            }
            let action = finding["suggested_action"].as_str().unwrap_or("");
            assert!(
                !action.is_empty(),
                "{path} coverage.missing needs a suggested_action"
            );
            assert!(
                !action.contains("tests gate failed"),
                "{path} suggested_action must stay an action, got {action}"
            );
        }
    }
}

#[test]
fn web_pack_reports_markup_and_missing_files_with_locations() {
    let (code, card, _, stderr) = analyze(&["testdata/web_site"]);
    assert_eq!(code, 0, "stderr={stderr}\ncard={card}");
    assert_eq!(card["pack"], "web");
    assert!(card["gates"]
        .as_array()
        .unwrap()
        .iter()
        .any(|gate| { gate["id"] == "html" && gate["pass"] == true && gate["enforced"] == true }));
    assert!(card["gates"].as_array().unwrap().iter().any(|gate| {
        gate["id"] == "links" && gate["pass"] == true && gate["enforced"] == false
    }));

    let (code, markdown, stderr) = analyze_raw(&["testdata/web_site_bad", "--format", "md"]);
    assert_eq!(code, 1, "stderr={stderr}\n{markdown}");
    assert!(
        markdown.contains("html.doctype") && markdown.contains("index.html:"),
        "{markdown}"
    );
    assert!(markdown.contains("links.missing"), "{markdown}");
    assert!(
        markdown.contains("html.unclosed") || markdown.contains("html.misnested"),
        "{markdown}"
    );
    let (pretty_code, pretty, pretty_err) =
        analyze_raw(&["testdata/web_site", "--format", "pretty"]);
    assert_eq!(pretty_code, 0, "{pretty_err}");
    assert_eq!(
        scrub_pretty(&pretty),
        include_str!("golden/web_site.pretty.txt")
    );
}

#[test]
fn a11y_stays_advisory_until_fail_on_names_it() {
    let (code, card, _, stderr) = analyze(&["testdata/a11y_page"]);
    assert_eq!(code, 0, "stderr={stderr}\ncard={card}");
    assert!(
        !rules(&card).iter().any(|rule| rule.starts_with("a11y.")),
        "{card}"
    );
    let (code, card, _, stderr) = analyze(&["testdata/a11y_page_bad", "--fail-on", "none"]);
    assert_eq!(code, 0, "stderr={stderr}\ncard={card}");
    assert!(rules(&card).contains(&"a11y.img-alt"), "{card}");
    let (code, card, _, stderr) = analyze(&["testdata/a11y_page_bad", "--fail-on", "a11y"]);
    assert_eq!(code, 1, "stderr={stderr}\ncard={card}");
    assert!(card["gates"]
        .as_array()
        .unwrap()
        .iter()
        .any(|gate| { gate["id"] == "a11y" && gate["pass"] == false && gate["enforced"] == true }));
}

#[test]
fn empty_fail_on_values_are_rejected() {
    let mut failures = Vec::new();
    for value in ["", ",", " "] {
        let (code, _stdout, stderr) = analyze_raw(&[
            "testdata/failing_test",
            "--format",
            "json",
            "--fail-on",
            value,
        ]);
        if code != 2 || !stderr.contains("--fail-on") {
            failures.push(format!(
                "--fail-on {value:?}: expected exit 2 and a --fail-on error, got exit {code}, stderr={stderr:?}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn narrowed_fail_on_reports_failed_enforced_gates() {
    let (code, stdout, stderr) = analyze_raw(&[
        "testdata/failing_test",
        "--format",
        "json",
        "--fail-on",
        "lint",
    ]);
    assert_eq!(code, 0, "stderr={stderr}");
    assert!(stderr.contains("tests"), "stderr={stderr:?}");
    let card: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(card["fail_on"], serde_json::json!(["lint"]), "{card}");

    let (code, stdout, stderr) = analyze_raw(&[
        "testdata/failing_test",
        "--format",
        "sarif",
        "--fail-on",
        "lint",
    ]);
    assert_eq!(code, 0, "stderr={stderr}");
    assert!(stderr.contains("tests"), "stderr={stderr:?}");
    let sarif: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(
        sarif["runs"][0]["properties"]["fail_on"],
        serde_json::json!(["lint"])
    );
}

#[test]
fn none_fail_on_reports_failed_enforced_gates() {
    let (code, stdout, stderr) = analyze_raw(&[
        "testdata/failing_test",
        "--format",
        "json",
        "--fail-on",
        "none",
    ]);
    assert_eq!(code, 0, "stderr={stderr}");
    assert!(stderr.contains("tests"), "stderr={stderr:?}");
    let card: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(card["fail_on"], serde_json::json!([]), "{card}");
}

#[test]
fn none_does_not_reenable_configured_web_gates() {
    let config = std::env::temp_dir().join(format!("sc-none-web-{}.toml", std::process::id()));
    std::fs::write(
        &config,
        "pack = \"web\"\n\n[gates]\nfail_on = [\"none\"]\n\n[links]\nenforce = true\n",
    )
    .unwrap();
    let config_s = config.to_string_lossy().to_string();
    let (code, stdout, stderr) = analyze_raw(&[
        "testdata/web_site_bad",
        "--format",
        "json",
        "--config",
        &config_s,
    ]);
    let _ = std::fs::remove_file(config);
    assert_eq!(code, 0, "stderr={stderr}");
    assert!(stderr.contains("links"), "stderr={stderr:?}");
    let card: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(card["fail_on"], serde_json::json!([]), "{card}");
    assert!(card["gates"].as_array().unwrap().iter().any(|gate| {
        gate["id"] == "links" && gate["pass"] == false && gate["enforced"] == true
    }));
}

#[test]
fn excluded_enforced_failures_warn_in_every_output_format() {
    let mut failures = Vec::new();
    for format in ["json", "md", "sarif", "html", "all", "pretty"] {
        let (code, _stdout, stderr) = analyze_raw(&[
            "testdata/failing_test",
            "--format",
            format,
            "--fail-on",
            "lint",
        ]);
        let warning_lines = stderr.lines().filter(|line| line.contains("tests")).count();
        if code != 0 || warning_lines != 1 {
            failures.push(format!(
                "--format {format}: expected exit 0 and one warning naming tests, got exit {code}, stderr={stderr:?}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// These tests analyze Node projects, so the analyzer needs the tool on PATH.
/// Without it the analyzer reports the toolchain as unavailable, which is the
/// correct result but not what the test checks. Fail loudly instead of passing.
fn require_on_path(tool: &str) {
    let found = std::env::var_os("PATH")
        .map(|path| {
            std::env::split_paths(&path).any(|dir| {
                // Windows installs node.exe and npm.cmd, so the bare name never matches there.
                dir.join(tool).is_file()
                    || dir.join(format!("{tool}.exe")).is_file()
                    || dir.join(format!("{tool}.cmd")).is_file()
            })
        })
        .unwrap_or(false);
    assert!(
        found,
        "this test analyzes a Node project and needs `{tool}` on PATH. Install Node (which provides node and npm) and rerun `cargo test -p sc-cli --test fixtures`."
    );
}

#[test]
fn coverage_packs_record_a_hit() {
    require_on_path("node");
    let packs = [
        "testdata/cov_node",
        "testdata/cov_bash",
        "testdata/cov_java",
        "testdata/cov_csharp",
        "testdata/cov_php",
        "testdata/cov_cpp",
    ];
    for path in packs {
        let (code, card, _, stderr) = analyze(&[path, "--budget-seconds", "600"]);
        assert_eq!(code, 0, "{path} stderr={stderr}\ncard={card}");
        assert!(
            card["engines_run"]
                .as_array()
                .unwrap()
                .iter()
                .any(|engine| engine == "coverage"),
            "{path} did not read a coverage report\n{card}"
        );
        let cov = card["crap"]["worst"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["symbol"] == "choose")
            .and_then(|row| row["coverage"].as_f64())
            .unwrap_or(0.0);
        assert!(cov > 0.0, "{path} choose coverage is {cov}\n{card}");
    }
}

#[test]
fn missing_path_exits_2() {
    let (code, card, _, _) = analyze(&["testdata/does-not-exist"]);
    assert_eq!(code, 2);
    assert_eq!(card["verdict"], "fail");
    assert!(rules(&card).contains(&"engine.unavailable"));
}

#[test]
fn pretty_good_crate_matches_the_golden() {
    let (code, stdout, stderr) = analyze_raw(&[
        "testdata/good_crate",
        "--format",
        "pretty",
        "--budget-seconds",
        "180",
    ]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(
        scrub_pretty(&stdout),
        include_str!("golden/good_crate.pretty.txt")
    );
}

#[test]
fn pretty_failing_test_matches_the_golden() {
    let (code, stdout, stderr) = analyze_raw(&[
        "testdata/failing_test",
        "--format",
        "pretty",
        "--budget-seconds",
        "180",
    ]);
    assert_eq!(code, 1, "{stderr}");
    assert_eq!(
        scrub_pretty(&stdout),
        include_str!("golden/failing_test.pretty.txt")
    );
}

fn scrub_pretty(text: &str) -> String {
    let mut lines = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("sc ") {
            let mut parts: Vec<&str> = rest.split("  ").collect();
            if parts.len() >= 4 {
                parts[3] = "GITSHA STATE";
            }
            lines.push(format!("sc {}", parts.join("  ")));
        } else if line.starts_with("changed paths:") {
            continue;
        } else if line.starts_with("duration:") {
            lines.push("duration: DURs".to_string());
        } else {
            lines.push(line.to_string());
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// `--out` prints the short summary on stdout and writes the raw report to the file.
fn assert_short_summary(stdout: &str, report: &str) {
    assert!(
        stdout.lines().any(|line| line.starts_with("sc ")),
        "stdout should be the short summary:\n{stdout}"
    );
    assert!(
        stdout.contains(&format!("report: {report}")),
        "stdout should name the written report:\n{stdout}"
    );
    assert!(
        !stdout.trim_start().starts_with('{') && !stdout.contains("<!DOCTYPE html>"),
        "stdout should not be the raw report:\n{stdout}"
    );
}

fn analyze_raw(args: &[&str]) -> (i32, String, String) {
    let _guard = FIXTURE_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    let output = Command::new(env!("CARGO_BIN_EXE_sc"))
        .current_dir(workspace())
        .arg("analyze")
        .args(args)
        .output()
        .expect("spawn sc");
    let code = output.status.code().unwrap_or(101);
    (
        code,
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

#[test]
fn html_format_writes_a_self_contained_report() {
    let out = std::env::temp_dir().join(format!("sc-report-{}.html", std::process::id()));
    let out_s = out.to_string_lossy().to_string();
    let (code, stdout, stderr) =
        analyze_raw(&["testdata/good_crate", "--format", "html", "--out", &out_s]);
    assert_eq!(code, 0, "stderr={stderr}\n{stdout}");
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(
        written.trim_start().starts_with("<!DOCTYPE html>"),
        "file is not html"
    );
    assert!(written.contains("PASS"), "missing verdict");
    assert!(written.contains("worst crap"), "missing crap section");
    assert_short_summary(&stdout, &out_s);
    assert!(stdout.contains("PASS"), "summary missing verdict");
    assert_ne!(written.trim(), stdout.trim());
    for marker in ["unpkg", "cdn.", "http://", "https://"] {
        assert!(!written.contains(marker), "report fetches {marker}");
    }
    let _ = std::fs::remove_file(&out);
}

#[test]
fn all_format_writes_an_html_sibling() {
    let out = std::env::temp_dir().join(format!("sc-all-{}", std::process::id()));
    let out_s = out.to_string_lossy().to_string();
    let (code, stdout, stderr) =
        analyze_raw(&["testdata/good_crate", "--format", "all", "--out", &out_s]);
    assert_eq!(code, 0, "stderr={stderr}");
    // `--out` prints the short summary. The raw formats land in sibling files.
    assert_short_summary(&stdout, &out_s);
    let html = std::fs::read_to_string(out.with_extension("html")).unwrap();
    assert!(html.contains("<!DOCTYPE html>"));
    for ext in ["json", "md", "sarif", "html"] {
        let _ = std::fs::remove_file(out.with_extension(ext));
    }
}

#[test]
fn fail_on_changes_exit_code_without_hiding_enforced_failures_in_any_report() {
    let out = std::env::temp_dir().join(format!("sc-all-verdict-{}.html", std::process::id()));
    let out_s = out.to_string_lossy().to_string();
    let (code, stdout, stderr) = analyze_raw(&[
        "testdata/secret_token",
        "--format",
        "all",
        "--out",
        &out_s,
        "--fail-on",
        "none",
    ]);
    assert_eq!(code, 0, "stderr={stderr}\n{stdout}");
    assert_short_summary(&stdout, &out_s);

    let card: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(out.with_extension("json")).expect("json sibling written"),
    )
    .expect("json sibling parses");
    assert_eq!(card["verdict"], "fail", "{card}");
    let secrets_gate = card["gates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|gate| gate["id"] == "secrets")
        .expect("secrets gate");
    assert_eq!(secrets_gate["pass"], false, "{card}");
    assert_eq!(secrets_gate["enforced"], true, "{card}");

    let markdown = std::fs::read_to_string(out.with_extension("md")).unwrap();
    assert!(markdown.contains("**Verdict:** fail"), "{markdown}");
    let html = std::fs::read_to_string(out.with_extension("html")).unwrap();
    assert!(
        html.contains("<span class=\"verdict fail\">FAIL</span>"),
        "{html}"
    );
    let sarif: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.with_extension("sarif")).unwrap())
            .unwrap();
    assert_eq!(sarif["runs"][0]["properties"]["scorecardVerdict"], "fail");
    let sarif_secrets_gate = sarif["runs"][0]["properties"]["scorecardGates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|gate| gate["id"] == "secrets")
        .expect("SARIF secrets gate");
    assert_eq!(sarif_secrets_gate["pass"], false);
    assert_eq!(sarif_secrets_gate["enforced"], true);

    for ext in ["json", "md", "sarif", "html"] {
        let _ = std::fs::remove_file(out.with_extension(ext));
    }
}

#[test]
fn config_init_writes_a_starter_and_does_not_overwrite() {
    let home = std::env::temp_dir().join(format!("sc-user-cfg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    // Documented location: ~/.config/sc on Unix, and %APPDATA%\sc on Windows.
    // A HOME override has no APPDATA of its own, so Windows uses the profile's
    // AppData\Roaming default.
    let cfg = if cfg!(windows) {
        home.join("AppData")
            .join("Roaming")
            .join("sc")
            .join("analyzer.toml")
    } else {
        home.join(".config/sc/analyzer.toml")
    };
    let path_out = sc_with_home(&home, &["config", "path"]);
    assert_eq!(path_out.0, 0, "{}", path_out.2);
    assert_eq!(path_out.1.trim(), cfg.display().to_string());
    let wrote = sc_with_home(&home, &["config", "init"]);
    assert_eq!(wrote.0, 0, "{}", wrote.2);
    assert!(wrote.1.contains("Wrote "));
    let starter = std::fs::read_to_string(&cfg).unwrap();
    assert!(starter.starts_with("# Scorecard configuration."));
    std::fs::write(&cfg, "keep\n").unwrap();
    let kept = sc_with_home(&home, &["config", "init"]);
    assert_eq!(kept.0, 0, "{}", kept.2);
    assert!(kept.1.contains("left unchanged"));
    assert!(kept.1.contains("sc config init --force"));
    assert_eq!(std::fs::read_to_string(&cfg).unwrap(), "keep\n");
    let forced = sc_with_home(&home, &["config", "init", "--force"]);
    assert_eq!(forced.0, 0, "{}", forced.2);
    assert!(std::fs::read_to_string(&cfg)
        .unwrap()
        .starts_with("# Scorecard configuration."));
    // On Windows the profile falls back to USERPROFILE and APPDATA applies, so
    // every profile source must go for the init to have no home to write to.
    let missing = Command::new(env!("CARGO_BIN_EXE_sc"))
        .env_remove("HOME")
        .env_remove("USERPROFILE")
        .env_remove("APPDATA")
        .args(["config", "init"])
        .output()
        .unwrap();
    assert_ne!(missing.status.code(), Some(0));
    let err = String::from_utf8_lossy(&missing.stderr);
    // The profile message differs by platform ("HOME is not set." on Unix, "Neither
    // HOME nor USERPROFILE is set." on Windows); the shared part is what matters.
    assert!(err.contains("cannot be created"), "{err}");
    assert!(err.contains("sc config init"), "{err}");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn cpp_missing_header_fails_the_types_gate() {
    // A missing #include is a compile failure, not a missing compiler.
    let (code, card, _, stderr) = analyze(&["testdata/cpp_missing_header"]);
    assert_eq!(code, 1, "stderr={stderr}\ncard={card}");
    let compile_gate = card["gates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|gate| gate["id"] == "types")
        .expect("types gate missing");
    assert!(
        !compile_gate["pass"].as_bool().unwrap(),
        "types gate should fail: {card}"
    );
    assert!(
        compile_gate["enforced"].as_bool().unwrap(),
        "types gate should be enforced: {card}"
    );
    let compile_findings: Vec<_> = card["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["engine"] == "compile" && f["severity"] == "error")
        .collect();
    assert!(
        !compile_findings.is_empty(),
        "expected a compile error finding: {card}"
    );
}

#[test]
fn node_not_found_output_fails_the_tests_gate() {
    require_on_path("npm");
    // A test script that outputs "not found" and exits 1 is a real test
    // failure, not evidence that npm is missing.
    let (code, card, _, stderr) = analyze(&["testdata/node_not_found_output"]);
    assert_eq!(code, 1, "stderr={stderr}\ncard={card}");
    let tests_gate = card["gates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|gate| gate["id"] == "tests")
        .expect("tests gate missing");
    assert!(
        !tests_gate["pass"].as_bool().unwrap(),
        "tests gate should fail: {card}"
    );
    assert!(
        tests_gate["enforced"].as_bool().unwrap(),
        "tests gate should be enforced: {card}"
    );
    let gate_reason = tests_gate["reason"].as_str().unwrap_or("");
    assert!(
        !gate_reason.contains("no test script"),
        "reason should not say no test script: {card}"
    );
}

fn runtime_github_token() -> String {
    let parts = ["Ab", "3k", "Qm", "9Z", "nR", "4p", "Lx", "7w"];
    let tail: String = parts.iter().cycle().take(18).copied().collect();
    format!("ghp_{tail}")
}

#[test]
fn tracked_vendor_dist_and_build_fail_the_secrets_gate() {
    let token = runtime_github_token();
    let root = std::env::temp_dir().join(format!("sc-secrets-tracked-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("vendor/dep")).unwrap();
    std::fs::create_dir_all(root.join("dist")).unwrap();
    std::fs::create_dir_all(root.join("build")).unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\npath = \"src/lib.rs\"\n",
    )
    .unwrap();
    std::fs::write(root.join("src/lib.rs"), "pub fn ok() {}\n").unwrap();
    std::fs::write(
        root.join("vendor/dep/lib.js"),
        format!("const V = \"{token}\";\n"),
    )
    .unwrap();
    std::fs::write(root.join("dist/app.js"), format!("var k=\"{token}\";\n")).unwrap();
    std::fs::write(root.join("build/c.txt"), format!("k={token}\n")).unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(args)
            .output()
            .expect("git");
        assert!(output.status.success(), "git {args:?}: {output:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&[
        "-c",
        "user.name=Scorecard test",
        "-c",
        "user.email=sc-test@example.com",
        "commit",
        "-q",
        "-m",
        "v",
    ]);
    let root_str = root.to_str().expect("utf-8 temp path");
    let (code, card, _, stderr) = analyze(&[root_str, "--format", "json"]);
    assert_eq!(code, 1, "stderr={stderr}\ncard={card}");
    let secrets_gate = card["gates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|gate| gate["id"] == "secrets")
        .expect("secrets gate");
    assert!(
        !secrets_gate["pass"].as_bool().unwrap(),
        "secrets gate should fail: {card}"
    );
    let secret_files: Vec<&str> = card["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|finding| {
            finding["severity"].as_str() == Some("error")
                && finding["rule"]
                    .as_str()
                    .is_some_and(|rule| rule.starts_with("secrets."))
        })
        .filter_map(|finding| finding["file"].as_str())
        .collect();
    for file in ["vendor/dep/lib.js", "dist/app.js", "build/c.txt"] {
        assert!(
            secret_files.contains(&file),
            "missing {file} in {secret_files:?} card={card}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn committed_sc_binary_does_not_flag_secrets_on_sc() {
    let root = std::env::temp_dir().join(format!("sc-secrets-binary-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\npath = \"src/lib.rs\"\n",
    )
    .unwrap();
    std::fs::write(root.join("src/lib.rs"), "pub fn ok() {}\n").unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_sc"), root.join("sc")).expect("copy sc binary");
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(args)
            .output()
            .expect("git");
        assert!(output.status.success(), "git {args:?}: {output:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&[
        "-c",
        "user.name=Scorecard test",
        "-c",
        "user.email=sc-test@example.com",
        "commit",
        "-q",
        "-m",
        "init",
    ]);
    let root_str = root.to_str().expect("utf-8 temp path");
    let (_code, card, _, stderr) = analyze(&[root_str, "--format", "json"]);
    let bad_on_sc = card["findings"]
        .as_array()
        .unwrap_or_else(|| panic!("findings array: {card} stderr={stderr}"))
        .iter()
        .filter(|finding| {
            finding["file"].as_str() == Some("sc")
                && finding["severity"].as_str() == Some("error")
                && finding["rule"]
                    .as_str()
                    .is_some_and(|rule| rule.starts_with("secrets."))
        })
        .collect::<Vec<_>>();
    assert!(bad_on_sc.is_empty(), "{bad_on_sc:?} card={card}");
    let _ = std::fs::remove_dir_all(&root);
}

fn sc_with_home(home: &std::path::Path, args: &[&str]) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_sc"))
        .env("HOME", home)
        .args(args)
        .output()
        .expect("spawn sc");
    (
        output.status.code().unwrap_or(101),
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

fn copy_fixture(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name == "target" {
            continue;
        }
        let dest = to.join(&name);
        if entry.file_type().unwrap().is_dir() {
            copy_fixture(&entry.path(), &dest);
        } else {
            std::fs::copy(entry.path(), dest).unwrap();
        }
    }
}

#[test]
fn baseline_fails_only_on_findings_missing_from_the_baseline() {
    let dir = std::env::temp_dir().join(format!("sc-baseline-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy_fixture(&workspace().join("testdata/failing_test"), &dir);
    let root = dir.display().to_string();
    let write = [
        root.as_str(),
        "--format",
        "json",
        "--fail-on",
        "tests",
        "--budget-seconds",
        "180",
        "--write-baseline",
    ];
    let (code, _, stderr) = analyze_raw(&write);
    assert_eq!(code, 1, "{stderr}");
    assert!(dir.join(".sc/baseline.json").is_file(), "{stderr}");

    let gate = [
        root.as_str(),
        "--format",
        "json",
        "--fail-on",
        "tests",
        "--budget-seconds",
        "180",
        "--baseline",
    ];
    let (code, _, stderr) = analyze_raw(&gate);
    assert_eq!(code, 0, "{stderr}");
    assert!(stderr.contains("fails only on findings in"), "{stderr}");
    assert!(
        !stderr.contains("although enforced gates failed"),
        "{stderr}"
    );

    // Same test binary as the known failure: `cargo test` stops after the first
    // failing binary, so a failure in tests/ would never run.
    let mut lib = std::fs::read_to_string(dir.join("src/lib.rs")).unwrap();
    lib.push_str(
        "\n#[cfg(test)]\nmod brand_new {\n    #[test]\n    fn brand_new_failure() {\n        assert_eq!(1, 2);\n    }\n}\n",
    );
    std::fs::write(dir.join("src/lib.rs"), lib).unwrap();
    let (code, _, stderr) = analyze_raw(&gate);
    assert_eq!(code, 1, "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn baseline_without_a_file_exits_2_and_names_the_fix() {
    let dir = std::env::temp_dir().join(format!("sc-baseline-missing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy_fixture(&workspace().join("testdata/failing_test"), &dir);
    let root = dir.display().to_string();
    let (code, _, stderr) = analyze_raw(&[root.as_str(), "--baseline", "--budget-seconds", "180"]);
    assert_eq!(code, 2, "{stderr}");
    assert!(stderr.contains("sc analyze --write-baseline"), "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn gate<'a>(card: &'a serde_json::Value, id: &str) -> &'a serde_json::Value {
    card["gates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|gate| gate["id"] == id)
        .unwrap_or_else(|| panic!("no {id} gate: {card}"))
}

fn crap_coverage(card: &serde_json::Value, symbol: &str) -> f64 {
    card["crap"]["worst"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["symbol"] == symbol)
        .and_then(|row| row["coverage"].as_f64())
        .unwrap_or_else(|| panic!("{symbol} has no CRAP row: {card}"))
}

#[test]
fn ruby_pack_is_opt_in_and_enforces_types_tests_and_crap() {
    let ruby = std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path)
            .any(|dir| dir.join("ruby").is_file() || dir.join("ruby.exe").is_file())
    });
    assert!(
        ruby,
        "this test analyzes a Ruby project and needs `ruby` on PATH. Install Ruby and rerun `cargo test -p sc-cli --test fixtures`."
    );

    // No marker selects Ruby, so the same tree without --pack is not analyzed.
    let (code, _, _, _) = analyze(&["testdata/ruby_pack"]);
    assert_eq!(code, 2);

    let (code, card, _, stderr) = analyze(&["testdata/ruby_pack", "--pack", "ruby"]);
    assert_eq!(code, 0, "stderr={stderr}\ncard={card}");
    assert_eq!(card["pack"], "ruby");
    for id in ["types", "tests", "crap", "secrets"] {
        assert_eq!(gate(&card, id)["enforced"], true, "{id} {card}");
        assert_eq!(gate(&card, id)["pass"], true, "{id} {card}");
    }
    // Both branches of `choose` run; `unused` is never called, so its `def`
    // line must not count as covered.
    assert_eq!(crap_coverage(&card, "choose"), 1.0, "{card}");
    assert_eq!(crap_coverage(&card, "unused"), 0.0, "{card}");

    let (code, card, _, stderr) = analyze(&["testdata/ruby_pack_fail", "--pack", "ruby"]);
    assert_eq!(code, 1, "stderr={stderr}\ncard={card}");
    assert_eq!(gate(&card, "tests")["enforced"], true, "{card}");
    assert_eq!(gate(&card, "tests")["pass"], false, "{card}");
    assert!(rules(&card).contains(&"test.failed"), "{card}");
}
