// SPDX-License-Identifier: MIT
//! Deterministic engines. They return findings and never print diagnostics.

mod a11y;
mod cargo_test;
mod clippy;
mod command;
mod compile;
mod coverage;
mod crap;
mod facts;
mod html_doc;
mod links;
mod manifest;
mod mutation;
mod pack;
mod pack_cov;
mod pipeline;
mod poly_cc;
mod python;
mod python_imports;
mod ruby_cc;
mod ruby_plan;
mod rust_toolchain;
mod scope;
mod secrets;
mod spec_check;
mod toolchain;
mod toolchain_plans;
mod weakening;

pub use pack::detected_pack_names;
pub use pipeline::{
    analyze, analyze_with_generated_paths, AnalyzeOutput, AnalyzeRequest, ProgressCallback,
    RunStatus,
};
pub use python::has_tests as has_pytest_suite;
pub use scope::os_metadata_warning;
pub use toolchain_plans::c_family_present;
