//! Run the production account/provider tests without starting Tauri or hardware.
#![allow(dead_code, unused_imports)]
#[path = "../../src-tauri/src/local_telemetry.rs"]
pub mod local_telemetry;

// The account harness has no live desktop agent. The unrelated live usage
// provider reports its normal unavailable state in this standalone crate.
mod local_widget_data {
    pub(crate) fn agent_usage_counts() -> Option<(u64, u64)> { None }
}

#[path = "../../src-tauri/src/user_home.rs"]
mod user_home;

// The isolated account tests do not read system-wide activity.
mod desktop_activity {
    pub(crate) fn snapshot() -> Result<serde_json::Value, String> {
        Err("desktop activity unavailable in account tests".into())
    }
}
