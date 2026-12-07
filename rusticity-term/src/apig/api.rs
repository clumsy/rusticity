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
    /// As read: REST APIs only.
    pub security_policy: String,
}

pub(crate) const COLUMNS: Spec<RestApi> = &[
    ("Name", |a| a.name.clone()),
    ("Description", |a| a.description.clone()),
    ("ID", |a| a.id.clone()),
    ("Protocol", protocol),
    ("API endpoint type", endpoint_type),
    ("Created", |a| format_iso_timestamp(&a.created_date)),
    ("Security policy", |a| a.security_policy.clone()),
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

/// The API status read for a REST API; HTTP and WebSocket APIs have none.
fn api_status(api: &RestApi) -> String {
    super::format_status(&api.status).0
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
    fn api_status_is_the_one_read() {
        use ratatui::style::Color;
        let mut rest = api("REST");
        for (read, shown, color) in [
            ("AVAILABLE", "✅ Available", Some(Color::Green)),
            ("UPDATING", "⏳ Updating", Some(Color::Yellow)),
            ("PENDING", "⏳ Pending", Some(Color::Yellow)),
            ("FAILED", "Failed", Some(Color::Red)),
        ] {
            rest.status = read.into();
            assert_eq!(cell("API status", &rest), shown, "{read}");
            assert_eq!(crate::vpc::list::style(shown).fg, color, "{read}");
        }
        // A disabled default endpoint is not a status.
        rest.status = "AVAILABLE".into();
        rest.disable_execute_api_endpoint = true;
        assert_eq!(cell("API status", &rest), "✅ Available");
        // GetApis returns no status for HTTP and WebSocket APIs.
        for protocol in ["HTTP", "WEBSOCKET"] {
            assert_eq!(cell("API status", &api(protocol)), "-", "{protocol}");
        }
    }

    #[test]
    fn security_policy_is_the_one_read() {
        let mut rest = api("REST");
        rest.security_policy = "SecurityPolicy_TLS13_1_3_2025_09".into();
        assert_eq!(
            cell("Security policy", &rest),
            "SecurityPolicy_TLS13_1_3_2025_09"
        );
        // GetApis returns no policy for HTTP and WebSocket APIs.
        for protocol in ["HTTP", "WEBSOCKET"] {
            assert_eq!(cell("Security policy", &api(protocol)), "-", "{protocol}");
        }
    }
}
