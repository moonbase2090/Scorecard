# Packs

`sc` detects one language pack from the tree. For a monorepo with separate
language-pack roots, opt in to sequential analysis with `pack = "multi"` in
`analyzer.toml` or `sc analyze --pack multi`. Scorecard analyzes each discovered
root in order, shares the run budget, and writes one root-relative report with
`pack: "multi"`. Existing automatic detection remains unchanged. A project with
one root can use `multi` too; it keeps that pack's normal workspace behavior.

| Marker | Pack |
|---|---|
| `Cargo.toml` | Rust |
| `package.json` with JavaScript or TypeScript in the tree | Node |
| a Python manifest (`pyproject.toml`, `requirements.txt`, `setup.py`, or `Pipfile`) | Python |
| a top-level, `scripts/`, or `bin/` shell file, and no other marker | Bash |
| `go.mod` | Go |
| `pom.xml` or Gradle | Java |
| a `.csproj` or `.sln` anywhere in the tree | C# |
| `composer.json` | PHP |
| `CMakeLists.txt`, or a `Makefile` / `configure` / `configure.ac` together with a `.c`, `.cc`, `.cpp`, or `.cxx` file. Headers do not select C++ | C++ |
| `index.html` or another root `.html` file, and no manifest | Web |
| none: pass `--pack ruby` or set `pack = "ruby"` | Ruby |

When several markers match, the run stays ambiguous unless only one of those languages has source files. A larger file count does not choose a pack. Set `pack` in `analyzer.toml`, or pass `--pack`. A `package.json` beside only shell scripts is Bash, not Node. A shell script does not hide C or C++ sources. Headers do not select C++ and do not force a pack on a Python project. `command` is only an override: it runs secrets plus a lint command you set yourself. A root HTML file does not override a manifest such as `package.json`. Pass `--pack web` when a manifest is present and the tree is still a static site.

The web pack needs no external tools. It parses HTML with `html5ever`, checks internal `href` and `src` paths against the tree, and scores CRAP on `.js` files and inline scripts. Secrets use the same patterns as the other packs. The `html` gate is enforced when `fail_on` is the built-in list or names `html`. Set `[html] enforce = "off"` to report markup without failing the process, or `"on"` to enforce it on a custom `fail_on` list. The `links` gate is advisory unless `fail_on` names `links` or `[links] enforce = true`. Accessibility checks are the `a11y` engine. See `docs/a11y.md`. The gate is advisory unless `fail_on` names `a11y` or `[a11y] enforce = true`.

A gate with `enforced: false` is reported and does not fail the process. Rust enforces types, tests, CRAP, secrets, and lint. An undeclared dependency is advisory (`sca`) and does not change the exit code. Python enforces `python3 -m compileall`, pytest when a suite is present (`test/`, `tests/`, a root `test_*.py` or `*_test.py`, or a pytest config), Ruff, secrets, and CRAP. A local Python module is not a finding. Imports are read from code, not from docstrings or comments. `_typeshed`, `import setuptools` in `setup.py`, and an import inside `try` / `except ImportError` are not findings. A dependency named in `pyproject.toml`, `requirements.txt`, `setup.cfg`, or `setup.py` `install_requires` is declared. An installed or published import missing from those files is the same advisory (`sca.undeclared_dependency`). `sca.hallucinated_import` is only a name that resolves nowhere. Python first tries `pytest --cov`, then falls back to `coverage.py` when needed. The other packs use the same CRAP formula.

| Pack | Coverage report |
|---|---|
| Node | `.sc/coverage/coverage-final.json` from c8 or nyc |
| Java | `target/site/jacoco/jacoco.xml` |
| C# | `.sc/coverage/csharp.cobertura.xml` |
| PHP | `.sc/coverage/clover.xml` from PHPUnit with pcov |
| Bash | `.sc/coverage/kcov` Cobertura |
| C++ | `.sc/coverage/cpp.info` from lcov after CTest |
| Go | `go test -coverprofile` |
| Ruby | `.sc/coverage/ruby.info`, written by Ruby's `Coverage` module |

### Gate matrix

Each row lists the gates a pack runs. **Enforced** gates set exit 1 when they fail (the default `fail_on` list is `types,tests,crap,secrets,lint`). **Advisory** gates are reported and do not change the exit code. A gate marked *when the tool is present* is advisory on a machine without that tool, with the reason the report gives. Coverage source is the report the `crap` gate reads.

| Pack | Enforced | Advisory | Coverage source |
|---|---|---|---|
| Rust | types, tests, crap, lint, secrets | sca | `cargo llvm-cov` |
| Node | types (`node --check`), crap, secrets | tests (until a `test` script exists), lint (until eslint is configured), sca | c8 or nyc, `coverage-final.json` |
| Python | types (`compileall`), crap, lint (ruff), secrets | tests (until a pytest suite exists), sca | pytest-cov, falls back to coverage.py |
| Bash | types (`bash -n`), crap, secrets | tests (bats), lint (shellcheck), sca | kcov, Cobertura |
| Go | secrets; types, tests, lint when Go is installed | sca; crap until a coverage record exists | `go test -coverprofile` |
| Java | types, tests, crap, secrets | lint, sca | JaCoCo, `jacoco.xml` |
| C# | types, tests, secrets | lint (analyzers run in `dotnet build`), sca, crap until a coverage record exists | Cobertura, `csharp.cobertura.xml` |
| PHP | types, crap, secrets; tests when PHPUnit is installed | lint (phpstan), sca | PHPUnit with pcov, `clover.xml` |
| C++ | types, secrets | tests (CTest), lint (clang-tidy), sca, crap until a coverage record exists | lcov after CTest, `cpp.info` |
| Web | html, secrets | a11y, links, crap until a coverage record exists | none |
| Ruby | types (`ruby -wc`), crap, secrets; tests when a suite is present; lint when RuboCop is installed | sca | Ruby's `Coverage` module, `ruby.info` |
| Command | secrets, plus the lint command you set | sca | none |

Measured on the repository's test packs with the tools that were not installed on that machine, so the advisory reasons above are the ones the report gives. The Go row is not measured: Go was not installed there.

Node runs c8 or nyc with `--all`. For a Python `src/` layout, `sc` puts each source root first on `PYTHONPATH` while pytest or the `coverage.py` fallback runs. Tests import the checkout that coverage measures, even when another package copy is installed. Python passes each directory that holds a scored function to pytest-cov as a `--cov` source, and the fallback uses the same directories as `--source`. A file the tests never load is scored at 0% coverage instead of being left out.

The command pack has no coverage runner. When a pack writes no coverage report, no function is scored: the CRAP table is empty, and the `crap` gate is advisory with the reason that some functions have no coverage record and were not scored. The run reports `coverage.missing`.

Node checks JavaScript with `node --check`. When a `.ts` or `.tsx` file is present and `tsc` is on `PATH`, those files are typechecked even if tsconfig `include` skips them: with a `tsconfig.json`, `tsc --noEmit` uses a small config that extends it and lists every TypeScript file; without one, the files are passed on the command line. `node --check` still runs on `.js`, `.mjs`, and `.cjs` files. `npm test` runs when a test script exists. Bash uses `bash -n`, and `shellcheck` or `bats` when they are installed. Go runs `go build`, `go test -coverprofile`, and `go vet`. C files are checked with `cc -fsyntax-only -x c`. C++ files are checked with `g++ -fsyntax-only`. An undeclared identifier, a type error, a syntax error, or a bare `#include` fails the types gate. Every file is checked. `-I`, `-D`, and `-U` from the Makefile's `CFLAGS`, `CPPFLAGS`, and `CXXFLAGS` are passed through in that order, including `:=`, `?=`, and a later assignment that replaces the earlier flags. A later `-U` cancels an earlier `-D` of the same macro. `CFLAGS` is passed before `CPPFLAGS`, and `CXXFLAGS` before `CPPFLAGS`, matching `make`'s `COMPILE.c` and `COMPILE.cc`. An escaped space stays in the same argument. `make` expands a reference such as `$(DEFS)`, and an `ifeq` branch it does not take is not passed. When `make` cannot evaluate a variable or a conditional, the check stays advisory. `make` is not run when the Makefile includes another file, uses `$(shell)`, `$(eval)`, or `$(file)`, or assigns with `!=`, so the check does not rewrite the tree. A `-D` or `-I` only in a recipe, a recipe variable other than `CFLAGS`, `CPPFLAGS`, or `CXXFLAGS`, a target-specific flag, or a `Makefile` in a subdirectory stays advisory. Without `CMakeLists.txt` or `compile_commands.json`, the check is advisory only when every error is a missing header or file. Java, C#, and PHP run their compilers when `javac`, `dotnet`, or `php` is on `PATH`. If the host binary is missing and the `scorecard-tools` image is present, the same command runs in that image. Build it locally with `docker build -t scorecard-tools:latest docker/scorecard-tools`. No registry is required. The image includes Rust (`cargo`, `clippy`, `llvm-tools`, `cargo-llvm-cov`), Python (`python3`, `pytest`, `pytest-cov`, `ruff`, `uv`), and Go 1.27.1, plus the other pack tools. A missing compiler and a missing image are reported and do not fail the process.

`--diff` selects Rust `#[test]` names (`test_selection` is `rust-tests`). At a workspace root, `--diff` runs matching tests with `cargo test --workspace`, at most eight names; an empty set or a larger set runs the full workspace suite. When analyzing one workspace member, Cargo tests stay scoped to that package. The Python pack compiles, lints, and checks imports only in changed `.py` files, and runs pytest only on changed `test_*.py` and `*_test.py` files (`test_selection` is `diff-tests`). A diff with no Python tests does not run the rest of the suite. Secret findings are kept when their path changed. The other packs still use the full suite.

At a Cargo workspace root, `sc` runs `cargo check --workspace`, `cargo test --workspace`, `cargo llvm-cov --workspace`, and `cargo clippy --workspace`. When analyzing one member, those commands run only for that package, so failures in siblings do not fail the run. A standalone package is its own workspace root. `--diff` and `--paths` narrow the CRAP gate. Mutation, the spec check, and the LLM review are off unless you ask for them. A Cargo workspace is scored from each member's `src` directory, found with `cargo metadata`. A top-level `src` is included when it exists.

### Ruby (opt-in)

The Ruby pack runs only when you ask for it with `--pack ruby` or `pack = "ruby"` in `analyzer.toml`. No marker selects it yet, so a tree with a `Gemfile` is detected the same way as before, and `pack = "multi"` does not find Ruby roots.

- types: `ruby -wc` on each `.rb` file. A syntax error fails the gate; a warning does not.
- tests: RSpec when `spec/` holds a `*_spec.rb` file. Otherwise every `test/test_*.rb` and `test/*_test.rb` file is loaded by one `ruby -Ilib -Itest` process, so Minitest and test-unit run them. With a `Gemfile` and Bundler on `PATH`, tests and lint run under `bundle exec`. A tree with neither has no tests gate to fail.
- lint: RuboCop. A project `.rubocop.yml` is used as is. Without one, only the `Lint` cops run, so an unconfigured project is not failed on style.
- coverage: Ruby's own `Coverage` module is started before the tests load, so no gem is needed. It writes lcov to `.sc/coverage/ruby.info`. A `def` line counts as hit when its file loads, so each one takes the method's call count instead, and a method the tests never call scores 0%. Method counts need Ruby 2.5 or newer; older Ruby falls back to plain line coverage.
- complexity: methods are read from the source. A method spans its `def` to the matching `end`, and its name is `Class#method`, or `Class.method` for `def self.method` and `class << self`. A method defined with `define_method` or inside a string passed to `module_eval` is not scored.

Flags, output formats, and exit status are in the [CLI reference](reference/cli.md).

## Fixtures

| Path | What it checks |
|---|---|
| `testdata/failing_test` | Failing unit test. Exit 1, verdict `fail`, finding `test.failed` on that test. |
| `testdata/good_crate` | Small crate that typechecks and passes tests. Exit 0. |
| `testdata/workspace_src` | Virtual Cargo workspace with no top-level `src`. Exit 0. Scope includes both members, and CRAP is not zero. |
| `testdata/crap_untested` | CC-heavy `classify`, no tests. Exit 1, finding `crap.over_threshold`. |
| `testdata/crap_tested` | The same `classify` with tests that cover its branches. Exit 0 when llvm-cov is installed. |
| `testdata/fake_dep` | Uses `missing_crate` under `cfg(any())`. Exit 0. Warning `sca.undeclared_dependency`, disposition `ask`. |
| `testdata/local_mod` | `pub use` of a local `mod`. Exit 0. No dependency finding. |
| `testdata/py_local_import` | Imports a root module, root `conftest.py`, and a module on pytest `pythonpath`. Exit 0. No dependency finding. |
| `testdata/web_site` | Static HTML. Exit 0. Pack `web`. |
| `testdata/web_site_bad` | Missing doctype and viewport, a misnested tag, a missing local link, and a token. Exit 1. |

`sc analyze testdata/crap_untested` should finish in well under 30 seconds after dependencies are already fetched. These fixtures have no crates.io dependencies.

In tree mode the scorecard fields `loc_changed`, `files_changed`, and `coverage_changed` describe the analyzed `src` tree, not a git diff. `hallucinated_imports` and `undeclared_dependencies` are 0. `mutation.status` is `skipped`. In `--diff` mode `scope.base` records the resolved base ref (omitted in other modes), and `crap_over_threshold` counts only changed functions.

A nested loop, and a `.clone()` that the loop collects, are not findings unless `engines.perf = true` in `analyzer.toml`. When that setting is on, those patterns are `perf.*` findings (disposition `ignore`) on product Rust. Each warning lowers the efficiency score by 0.05. Skipped: paths under `tests/` or `benches/` (mainly relevant with `--paths`), `src/test.rs` / `src/tests.rs`, inline `#[cfg(test)]` / `#[…::test]` items, files loaded by an out-of-line `#[cfg(test)] mod name;` (looked up from the whole tree, including on `--diff`), and children under that module's directory. A `#[cfg(all(test, …))]` or `#[cfg(any(test, …))]` item is still scanned.

`.github` is not required. `action/action.yml` installs `sc`, runs it, and uploads SARIF when the format is `sarif` or `all`.
