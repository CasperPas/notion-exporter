//! Library target — all pipeline modules, public so integration tests (E2E)
//! can drive them. The binary (`main.rs`) only adds the eframe app shell.

pub mod export;
pub mod fsname;
pub mod load;
pub mod notion_api;
pub mod tree;
pub mod ui;
pub mod untitled;
