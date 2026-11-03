// SPDX-License-Identifier: MIT
//! Commands for the Ruby pack.
//!
//! - types: `ruby -wc` on each `.rb` file.
//! - tests: RSpec when `spec/` holds a `*_spec.rb`, otherwise each Minitest
//!   or test-unit file under `test/` (`test_*.rb`, `*_test.rb`), loaded by one
//!   `ruby` process. With a `Gemfile` and Bundler on `PATH`, tests and lint
//!   run under `bundle exec`.
//! - lint: RuboCop. A project `.rubocop.yml` is used as is; without one, only
//!   the `Lint` cops run, so an unconfigured project is not failed on style.
//! - coverage: Ruby's own `Coverage` module, started before the tests load,
//!   written as lcov to `.sc/coverage/ruby.info`. No gem is needed.

use std::path::Path;

use crate::toolchain::{shell_quote, which, Step};
use crate::toolchain_plans::{list_files, via};

/// The lcov report the coverage helper writes, relative to the project root.
pub(crate) const REPORT: &str = ".sc/coverage/ruby.info";

/// Ruby run before the tests: it starts `Coverage` and, at exit, writes each
/// project file's line hits as lcov. A `def` line counts as hit when the file
/// loads, so its hit is replaced by the method's call count; an uncalled
/// method then scores 0%. Files under `vendor/` and `.bundle/` are left out.
/// A failure here is caught, so it never changes the test exit status.
/// Ruby older than 2.5 has no `methods:` option, so it falls back to plain
/// line coverage there.
const COVERAGE_HELPER: &str = concat!(
    "require \"coverage\"; begin; Coverage.start(lines: true, methods: true); rescue ArgumentError; Coverage.start; end; ",
    "sc_roots = [Dir.pwd, File.realpath(Dir.pwd)].uniq; ",
    "at_exit { begin; require \"fileutils\"; ",
    "dir = File.join(Dir.pwd, \".sc\", \"coverage\"); FileUtils.mkdir_p(dir); ",
    "File.open(File.join(dir, \"ruby.info\"), \"w\") { |io| ",
    "Coverage.result.each { |path, data| ",
    "root = sc_roots.find { |r| path.start_with?(r + \"/\") }; next unless root; ",
    "rel = path[(root.length + 1)..-1]; next if rel.start_with?(\"vendor/\", \".bundle/\"); ",
    "lines = (data.is_a?(Array) ? data : (data[:lines] || [])).dup; ",
    "(data.is_a?(Hash) ? (data[:methods] || {}) : {}).each { |key, calls| at = key[2] - 1; lines[at] = calls if lines[at] }; ",
    "io.puts \"SF:#{rel}\"; ",
    "lines.each_with_index { |hits, i| io.puts \"DA:#{i + 1},#{hits}\" if hits }; ",
    "io.puts \"end_of_record\" } }; ",
    "rescue Exception => e; warn \"sc: ruby coverage not written: #{e.message}\"; end }; "
);

/// Loads each test file named on the command line, so Minitest and
/// test-unit run them at exit. `ARGV` is cleared first so the runners do not
/// read the file names as their own options.
const TEST_LOADER: &str =
    "sc_files = ARGV.dup; ARGV.clear; sc_files.each { |f| require File.expand_path(f) }";

/// What the plan runs, before checking which tools are installed.
struct Commands {
    types: Option<String>,
    /// The binary that must be present, the command, and the reason when
    /// there is nothing to run.
    tests: (Option<(&'static str, String)>, &'static str),
    lint: Option<(&'static str, String)>,
}

fn commands(files: &[String], rubocop_config: bool, bundled: bool, coverage: bool) -> Commands {
    let prefix = if bundled { "bundle exec " } else { "" };
    let runner = |bin: &'static str| if bundled { "bundle" } else { bin };
    let has_specs = files
        .iter()
        .any(|file| file.starts_with("spec/") && file.ends_with("_spec.rb"));
    let tests: Vec<&String> = files
        .iter()
        .filter(|file| file.starts_with("test/") && is_test_file(file))
        .collect();

    let tests = if has_specs {
        let command = if coverage {
            format!(
                "{prefix}ruby -e {}",
                shell_quote(&format!(
                    "{COVERAGE_HELPER}load Gem.bin_path(\"rspec-core\", \"rspec\")"
                ))
            )
        } else {
            format!("{prefix}rspec")
        };
        (Some((runner("rspec"), command)), "rspec is not installed")
    } else if !tests.is_empty() {
        let script = if coverage {
            format!("{COVERAGE_HELPER}{TEST_LOADER}")
        } else {
            TEST_LOADER.to_string()
        };
        let mut command = format!("{prefix}ruby -Ilib -Itest -e {}", shell_quote(&script));
        for file in &tests {
            command.push(' ');
            command.push_str(&shell_quote(file));
        }
        (Some((runner("ruby"), command)), "ruby is not installed")
    } else {
        (
            None,
            "no Ruby tests found: add spec/*_spec.rb, or test/test_*.rb or test/*_test.rb",
        )
    };

    let lint = if files.is_empty() {
        None
    } else if rubocop_config {
        Some(format!("{prefix}rubocop --format simple"))
    } else {
        let mut command = format!("{prefix}rubocop --lint --format simple");
        for file in files {
            command.push(' ');
            command.push_str(&shell_quote(file));
        }
        Some(command)
    };

    Commands {
        types: (!files.is_empty()).then(|| check_each(files)),
        tests,
        lint: lint.map(|command| (runner("rubocop"), command)),
    }
}

pub(crate) fn plan(
    root: &Path,
    coverage: bool,
    exclude: &[String],
    include_generated: &[String],
) -> Vec<Step> {
    let files = list_files(root, &["rb"], exclude, include_generated);
    let bundled = root.join("Gemfile").is_file() && which("bundle");
    let planned = commands(
        &files,
        root.join(".rubocop.yml").is_file(),
        bundled,
        coverage,
    );
    let (tests, tests_absent) = planned.tests;
    vec![
        Step {
            gate: "types",
            engine: "compile",
            command: planned.types.and_then(|command| via("ruby", command)),
            absent: "ruby is not installed".into(),
            enforce: true,
            advisory_failure: false,
        },
        Step {
            gate: "tests",
            engine: "tests",
            command: tests.and_then(|(bin, command)| via(bin, command)),
            absent: tests_absent.into(),
            enforce: true,
            advisory_failure: false,
        },
        Step {
            gate: "lint",
            engine: "lint",
            command: planned.lint.and_then(|(bin, command)| via(bin, command)),
            absent: "rubocop is not installed".into(),
            enforce: true,
            advisory_failure: false,
        },
    ]
}

/// `ruby -wc` on each file: a syntax error exits non-zero, a warning does not.
fn check_each(files: &[String]) -> String {
    files
        .iter()
        .map(|file| format!("ruby -wc {} >/dev/null", shell_quote(file)))
        .collect::<Vec<_>>()
        .join(" && ")
}

fn is_test_file(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file);
    name.starts_with("test_") || name.ends_with("_test.rb")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(names: &[&str]) -> Vec<String> {
        let mut out: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        out.sort();
        out
    }

    #[test]
    fn minitest_files_load_in_one_process_with_coverage_first() {
        let tree = files(&[
            "lib/calc.rb",
            "test/test_calc.rb",
            "test/support/helper.rb",
            "test/calc_test.rb",
        ]);
        let planned = commands(&tree, false, false, true);
        let (bin, tests) = planned.tests.0.unwrap();
        assert_eq!(bin, "ruby");
        assert!(
            tests.starts_with(
                "ruby -Ilib -Itest -e 'require \"coverage\"; begin; Coverage.start(lines: true, methods: true); "
            ),
            "{tests}"
        );
        assert!(
            tests.contains("sc_files = ARGV.dup; ARGV.clear;"),
            "{tests}"
        );
        // The helper is not a test file; both test files are passed in order.
        assert!(
            tests.ends_with("}' 'test/calc_test.rb' 'test/test_calc.rb'"),
            "{tests}"
        );
        assert_eq!(
            planned.types.as_deref(),
            Some("ruby -wc 'lib/calc.rb' >/dev/null && ruby -wc 'test/calc_test.rb' >/dev/null && ruby -wc 'test/support/helper.rb' >/dev/null && ruby -wc 'test/test_calc.rb' >/dev/null")
        );

        let plain = commands(&tree, false, false, false);
        assert_eq!(
            plain.tests.0.unwrap().1,
            "ruby -Ilib -Itest -e 'sc_files = ARGV.dup; ARGV.clear; sc_files.each { |f| require File.expand_path(f) }' 'test/calc_test.rb' 'test/test_calc.rb'"
        );
    }

    #[test]
    fn rspec_wins_over_test_files_and_loads_through_ruby_for_coverage() {
        let tree = files(&["lib/calc.rb", "spec/calc_spec.rb", "test/test_calc.rb"]);
        let covered = commands(&tree, false, false, true);
        assert_eq!(covered.tests.1, "rspec is not installed");
        let (bin, command) = covered.tests.0.unwrap();
        assert_eq!(bin, "rspec");
        assert!(
            command.starts_with("ruby -e 'require \"coverage\";"),
            "{command}"
        );
        assert!(
            command.ends_with("load Gem.bin_path(\"rspec-core\", \"rspec\")'"),
            "{command}"
        );
        assert_eq!(
            commands(&tree, false, false, false).tests.0.unwrap().1,
            "rspec"
        );
    }

    #[test]
    fn a_gemfile_with_bundler_runs_tests_and_lint_under_bundle_exec() {
        let tree = files(&["lib/calc.rb", "spec/calc_spec.rb"]);
        let planned = commands(&tree, true, true, false);
        assert_eq!(
            planned.tests.0,
            Some(("bundle", "bundle exec rspec".into()))
        );
        assert_eq!(
            planned.lint,
            Some(("bundle", "bundle exec rubocop --format simple".into()))
        );
        // The syntax check needs only ruby.
        assert_eq!(
            planned.types.as_deref(),
            Some("ruby -wc 'lib/calc.rb' >/dev/null && ruby -wc 'spec/calc_spec.rb' >/dev/null")
        );
    }

    #[test]
    fn rubocop_runs_only_lint_cops_without_a_project_config() {
        let tree = files(&["lib/a.rb"]);
        assert_eq!(
            commands(&tree, false, false, false).lint,
            Some((
                "rubocop",
                "rubocop --lint --format simple 'lib/a.rb'".into()
            ))
        );
        assert_eq!(
            commands(&tree, true, false, false).lint,
            Some(("rubocop", "rubocop --format simple".into()))
        );
    }

    #[test]
    fn no_ruby_files_plan_nothing_and_say_why() {
        let planned = commands(&[], false, false, true);
        assert!(planned.types.is_none());
        assert!(planned.lint.is_none());
        assert!(planned.tests.0.is_none());
        assert_eq!(
            planned.tests.1,
            "no Ruby tests found: add spec/*_spec.rb, or test/test_*.rb or test/*_test.rb"
        );
    }

    #[test]
    fn test_file_names() {
        assert!(is_test_file("test/test_calc.rb"));
        assert!(is_test_file("test/models/calc_test.rb"));
        assert!(!is_test_file("test/support/helper.rb"));
        assert!(!is_test_file("test/testing.rb"));
    }
}
