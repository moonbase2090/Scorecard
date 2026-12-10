// SPDX-License-Identifier: MIT
use std::process::Command;

fn project(name: &str, file: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("sc-doctor-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join(file), "").unwrap();
    root
}

#[test]
fn doctor_with_no_tools_on_path_lists_each_missing_tool_and_exits_1() {
    let root = project("rust", "Cargo.toml");
    let empty = root.join("empty-path");
    std::fs::create_dir_all(&empty).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_sc"))
        .args(["doctor"])
        .arg(&root)
        .env("PATH", &empty)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    assert!(stdout.starts_with("rust pack\n"), "{stdout}");
    assert!(
        stdout.contains("MISSING   clippy (required, used for lint)\n            install: rustup component add clippy\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("install: rustup component add llvm-tools-preview && cargo install cargo-llvm-cov --locked"),
        "{stdout}"
    );
    assert!(stderr.contains("re-run `sc doctor`"), "{stderr}");
}

#[test]
fn doctor_on_a_pack_without_tools_exits_0() {
    let root = project("web", "index.html");
    let output = Command::new(env!("CARGO_BIN_EXE_sc"))
        .args(["doctor"])
        .arg(&root)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "web pack\n  no external tools needed\n"
    );
}

#[test]
fn doctor_summarizes_all_packs_and_hints_when_no_pack_matches() {
    let root = project("none", "notes.txt");
    let empty = root.join("empty-path");
    std::fs::create_dir_all(&empty).unwrap();
    let output = doctor(&root, &empty);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stdout}{stderr}");
    assert!(
        stderr.contains("no language pack matches") && stderr.contains("Pass --pack rust"),
        "{stderr}"
    );
    for heading in ["rust pack\n", "node pack\n", "python pack\n", "web pack\n"] {
        assert!(
            stdout.contains(heading),
            "missing {heading:?} in:\n{stdout}"
        );
    }
}

#[test]
fn doctor_explains_multi_pack_tool_checks() {
    let root = project("multi", "Cargo.toml");
    let output = Command::new(env!("CARGO_BIN_EXE_sc"))
        .args(["doctor", "--pack", "multi"])
        .arg(&root)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr)
        .contains("run `sc doctor` in each pack root to check its tools"));
}

fn fake_script(dir: &std::path::Path, name: &str, body: &str) {
    let path = dir.join(name);
    std::fs::write(&path, body).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn fake_tool(dir: &std::path::Path, name: &str) {
    fake_script(dir, name, "#!/bin/sh\nexit 0\n");
}

fn doctor(root: &std::path::Path, path_dir: &std::path::Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_sc"))
        .args(["doctor"])
        .arg(root)
        .env("PATH", path_dir)
        .output()
        .unwrap()
}

#[test]
fn doctor_refuses_an_ambiguous_tree_like_analyze_does() {
    let root = project("ambiguous", "Cargo.toml");
    std::fs::write(root.join("package.json"), "{}").unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/lib.rs"), "").unwrap();
    std::fs::write(root.join("src/index.js"), "").unwrap();
    let output = doctor(&root, &root);
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(
            "several language packs match (rust, node); set pack in analyzer.toml or pass --pack"
        ),
        "{stderr}"
    );
    assert_eq!(output.stdout, b"");
}

#[test]
#[cfg(unix)]
fn doctor_does_not_demand_gxx_for_a_c_only_tree() {
    let root = project("c-only", "main.c");
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    fake_tool(&bin, "cc");
    std::fs::write(root.join("Makefile"), "all:\n").unwrap();
    let output = doctor(&root, &bin);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{stdout}");
    assert!(stdout.contains("ok        cc\n"), "{stdout}");
    assert!(stdout.contains("missing   g++ (optional"), "{stdout}");
}

#[test]
#[cfg(unix)]
fn doctor_does_not_demand_pytest_without_a_suite() {
    let root = project("py-nosuite", "requirements.txt");
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    fake_script(
        &bin,
        "python3",
        "#!/bin/sh\ncase \"$*\" in\n  '--version') exit 0 ;;\n  *) exit 1 ;;\nesac\n",
    );
    fake_tool(&bin, "ruff");
    let output = doctor(&root, &bin);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{stdout}");
    assert!(
        stdout.contains("missing   pytest (optional, used for tests (no pytest suite found))"),
        "{stdout}"
    );
}

#[cfg(unix)]
fn python_project(name: &str, python: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let root = project(name, "requirements.txt");
    std::fs::create_dir_all(root.join("tests")).unwrap();
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    fake_tool(&bin, "python3");
    std::fs::write(bin.join("python3"), python).unwrap();
    fake_tool(&bin, "ruff");
    (root, bin)
}

#[test]
#[cfg(unix)]
fn uv_project_requires_uv_even_when_system_pytest_works() {
    for marker in ["uv.lock", ".venv"] {
        let (root, bin) = python_project(marker, "#!/bin/sh\nexit 0\n");
        if marker == ".venv" {
            std::fs::create_dir(root.join(marker)).unwrap();
        } else {
            std::fs::write(root.join(marker), "").unwrap();
        }
        let output = doctor(&root, &bin);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.code(), Some(1), "{stdout}");
        assert!(
            stdout.contains("MISSING   uv (required, used for tests via uv run)"),
            "{stdout}"
        );
        assert!(
            stdout.contains("install: python3 -m pip install uv"),
            "{stdout}"
        );
        assert!(!stdout.contains("pip install pytest"), "{stdout}");

        fake_tool(&bin, "uv");
        fake_script(
            &bin,
            "python3",
            "#!/bin/sh\ncase \"$*\" in\n  '--version') exit 0 ;;\n  *) exit 1 ;;\nesac\n",
        );
        let output = doctor(&root, &bin);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.code(), Some(0), "{stdout}");
        assert!(stdout.contains("ok        uv\n"), "{stdout}");
        assert!(
            stdout.contains("ok        pytest-cov or coverage.py\n"),
            "{stdout}"
        );
    }
}

#[test]
#[cfg(unix)]
fn python_suite_requires_coverage_tooling_unless_coverage_is_disabled() {
    let (root, bin) = python_project(
        "coverage",
        "#!/bin/sh\ncase \"$*\" in\n  '--version'|'-m pytest --version') exit 0 ;;\n  *) exit 1 ;;\nesac\n",
    );
    let output = doctor(&root, &bin);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{stdout}");
    assert!(stdout.contains("ok        pytest\n"), "{stdout}");
    assert!(
        stdout.contains("MISSING   pytest-cov or coverage.py (required, used for coverage, crap)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("install: python3 -m pip install pytest-cov"),
        "{stdout}"
    );

    for probe in ["-c import pytest_cov", "-m coverage --version"] {
        std::fs::write(bin.join("python3"), format!("#!/bin/sh\ncase \"$*\" in\n  '--version'|'-m pytest --version'|'{probe}') exit 0 ;;\n  *) exit 1 ;;\nesac\n")).unwrap();
        let output = doctor(&root, &bin);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
    }

    std::fs::write(
        bin.join("python3"),
        "#!/bin/sh\ncase \"$*\" in\n  '--version'|'-m pytest --version') exit 0 ;;\n  *) exit 1 ;;\nesac\n",
    )
    .unwrap();
    std::fs::write(root.join("analyzer.toml"), "[engines]\ncoverage = false\n").unwrap();
    let output = doctor(&root, &bin);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
#[cfg(unix)]
fn doctor_reports_broken_node_and_npm_stubs_and_exits_1() {
    let root = project("broken-node", "package.json");
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let stub = "#!/bin/sh\necho \"node: not installed yet, and installing it needs a network\" >&2\nexit 127\n";
    fake_script(&bin, "node", stub);
    fake_script(&bin, "npm", stub);

    let output = Command::new(env!("CARGO_BIN_EXE_sc"))
        .args(["doctor", "--pack", "node"])
        .arg(&root)
        .env("PATH", &bin)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    assert!(
        stdout.contains(
            "BROKEN    node (required, used for types, tests; found on PATH but failed to run)"
        ),
        "{stdout}"
    );
    assert!(
        stdout.contains(
            "broken    npm (optional, used for tests (npm test); found on PATH but failed to run)"
        ),
        "{stdout}"
    );
    assert!(!stdout.contains("ok        node"), "{stdout}");
    assert!(!stdout.contains("ok        npm"), "{stdout}");
    assert!(stderr.contains("re-run `sc doctor`"), "{stderr}");

    // Once the required tool works, a broken optional tool is still reported
    // without failing the exit code.
    fake_tool(&bin, "node");
    let output = Command::new(env!("CARGO_BIN_EXE_sc"))
        .args(["doctor", "--pack", "node"])
        .arg(&root)
        .env("PATH", &bin)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{stdout}");
    assert!(stdout.contains("ok        node\n"), "{stdout}");
    assert!(stdout.contains("broken    npm (optional"), "{stdout}");
}
