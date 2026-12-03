//! The APIs list: REST, HTTP and WebSocket APIs on the shared spec table,
//! in console column order.
use crate::common::format_iso_timestamp;
use crate::spec_table::Spec;
use std::collections::HashMap;

pub fn init(i18n: &mut HashMap<String, String>) {
    for (name, key) in LABELS {
        i18n.entry(key.to_string())
            .or_insert_with(|| name.to_string());
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(Default))]
pub struct RestApi {
    pub id: String,
    pub name: String,
    pub description: String,
    pub created_date: String,
    pub api_key_source: String,
    pub endpoint_configuration: String,
    pub protocol_type: String,
    pub disable_execute_api_endpoint: bool,
    pub status: String,
}

pub(crate) const COLUMNS: Spec<RestApi> = &[
    ("Name", |a| a.name.clone()),
    ("Description", |a| a.description.clone()),
    ("ID", |a| a.id.clone()),
    ("Protocol", protocol),
    ("API endpoint type", endpoint_type),
    ("Created", |a| format_iso_timestamp(&a.created_date)),
    ("Security policy", security_policy),
    ("API status", api_status),
];

/// The config keys of the column names, under `[columns.apig.api]`.
pub(crate) const LABELS: &[(&str, &str)] = &[
    ("Name", "column.apig.api.name"),
    ("Description", "column.apig.api.description"),
    ("ID", "column.apig.api.id"),
    ("Protocol", "column.apig.api.protocol"),
    ("API endpoint type", "column.apig.api.endpoint_type"),
    ("Created", "column.apig.api.created"),
    ("Security policy", "column.apig.api.security_policy"),
    ("API status", "column.apig.api.api_status"),
];

/// `Http` → `HTTP`, `Websocket` → `WEBSOCKET`.
fn protocol(api: &RestApi) -> String {
    match api.protocol_type.to_uppercase().as_str() {
        known @ ("HTTP" | "WEBSOCKET" | "REST") => known.to_string(),
        _ => api.protocol_type.clone(),
    }
}

/// `REGIONAL` → `Regional`, `EDGE` → `Edge-optimized`.
fn endpoint_type(api: &RestApi) -> String {
    match api.endpoint_configuration.to_uppercase().as_str() {
        "REGIONAL" => "Regional".into(),
        "EDGE" => "Edge-optimized".into(),
        "PRIVATE" => "Private".into(),
        _ => api.endpoint_configuration.clone(),
    }
}

/// A REST API shows its policy on its custom domain, not here.
fn security_policy(api: &RestApi) -> String {
    if api.protocol_type.eq_ignore_ascii_case("REST") {
        "-".into()
    } else {
        "TLS 1.2".into()
    }
}

/// `✅ Available` unless the default execute-api endpoint is disabled.
fn api_status(api: &RestApi) -> String {
    if api.disable_execute_api_endpoint {
        "Disabled".into()
    } else {
        "✅ Available".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(column: &str, api: &RestApi) -> String {
        let (_, read) = COLUMNS.iter().find(|(id, _)| *id == column).unwrap();
        crate::spec_table::value(&read(api))
    }

    fn api(protocol: &str) -> RestApi {
        RestApi {
            id: "test".into(),
            name: "Test".into(),
            protocol_type: protocol.into(),
            ..Default::default()
        }
    }

    #[test]
    fn every_column_has_its_config_key_in_column_order() {
        assert_eq!(COLUMNS.len(), 8);
        assert_eq!(LABELS.len(), COLUMNS.len());
        for ((name, _), (label, key)) in COLUMNS.iter().zip(LABELS) {
            assert_eq!(name, label);
            assert!(key.starts_with("column.apig.api."), "{key}");
        }
        let mut i18n = HashMap::new();
        init(&mut i18n);
        assert_eq!(i18n["column.apig.api.endpoint_type"], "API endpoint type");
    }

    #[test]
    fn protocol_is_capitalized() {
        assert_eq!(cell("Protocol", &api("Http")), "HTTP");
        assert_eq!(cell("Protocol", &api("Websocket")), "WEBSOCKET");
    }

    #[test]
    fn endpoint_type_is_formatted() {
        let mut api = api("HTTP");
        api.endpoint_configuration = "REGIONAL".into();
        assert_eq!(cell("API endpoint type", &api), "Regional");
        api.endpoint_configuration = "EDGE".into();
        assert_eq!(cell("API endpoint type", &api), "Edge-optimized");
    }

    #[test]
    fn api_status_is_available_in_green_unless_disabled() {
        let mut api = api("HTTP");
        assert_eq!(cell("API status", &api), "✅ Available");
        assert_eq!(
            crate::vpc::list::style(&cell("API status", &api)).fg,
            Some(ratatui::style::Color::Green)
        );
        api.disable_execute_api_endpoint = true;
        assert_eq!(cell("API status", &api), "Disabled");
    }

    #[test]
    fn security_policy_by_protocol() {
        assert_eq!(cell("Security policy", &api("REST")), "-");
        assert_eq!(cell("Security policy", &api("HTTP")), "TLS 1.2");
    }
}
