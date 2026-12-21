pub const PRODUCT_NAME: &str = "Sonjoo";
pub const AUDIT_USER_AGENT: &str = concat!("Sonjoo/", env!("CARGO_PKG_VERSION"));

mod captures;
pub mod context;
pub mod desktop;
pub mod donation;
pub mod engine;
mod explorer;
pub mod logs;
mod network_profile;
mod profiles;
mod report_fields;
pub mod reports;
mod resource;
pub mod rules;
mod run_diagnostics;
mod schedule;
pub mod server;
mod sheets;
pub mod storage;
mod validation;

mod crawl_inventory;
pub mod crawl_store;
mod peers;

pub mod site;

pub mod browser;
pub mod config;
pub mod crawler;
pub mod custom;
pub mod external;
pub mod mcp;
pub mod sitemap;
pub mod url_filter;

pub mod collation;

pub mod errors;
