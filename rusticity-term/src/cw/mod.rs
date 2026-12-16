pub mod actions;
pub mod alarm_inventory;
pub mod alarm_tabs;
pub mod alarms;
pub mod dashboards;
pub mod filters;
pub mod insights;
pub mod log_group_inventory;
pub mod log_group_search;
pub mod logs;
pub mod metrics;
pub mod tag;

// Re-export types
pub use alarms::{Alarm, AlarmColumn};
pub use logs::{EventColumn, LogGroupColumn, StreamColumn};
use std::collections::HashMap;
pub use tag::TagColumn;

pub fn init(i18n: &mut HashMap<String, String>) {
    alarms::init(i18n);
    logs::init(i18n);
}
