//! Independent, local validation of the built-in rule catalog.
#[path = "rule_validation/model.rs"]
mod model;
#[allow(dead_code)] // The same fixture server supports transport tests with other request fields.
mod network_support;
#[path = "rule_validation/runner.rs"]
mod runner;
#[path = "rule_validation/suite.rs"]
mod suite;

use model::Mode;

#[test]
fn registry_and_fixture_integrity() {
    suite::inventory().unwrap();
}

#[test]
fn context_cases() {
    runner::execute(Mode::Context).unwrap();
}

#[test]
fn http_cases() {
    runner::execute(Mode::Http).unwrap();
}

#[test]
fn crawl_cases() {
    runner::execute(Mode::Crawl).unwrap();
}

#[test]
#[ignore = "requires the configured Chromium executable"]
fn browser_cases() {
    runner::execute(Mode::Browser).unwrap();
}
