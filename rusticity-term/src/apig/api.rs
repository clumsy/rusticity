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

#[derive(Debug, Clone, Default)]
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
    pub api_endpoint: String,
    pub endpoint_access_mode: String,
    pub ip_address_type: String,
    pub version: String,
    pub tags: Vec<(String, String)>,
    pub binary_media_types: Vec<String>,
    pub minimum_compression_size: Option<i32>,
    pub route_selection_expression: String,
    pub cors_allow_origins: Vec<String>,
    pub warnings: Vec<String>,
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
    ("API key source", |a| {
        crate::ui::words::sentence(&a.api_key_source)
    }),
    ("Endpoint access mode", |a| {
        crate::ui::words::sentence(&a.endpoint_access_mode)
    }),
    ("Default endpoint", default_endpoint),
];

/// The columns a new tab shows; the rest are in preferences.
pub(crate) const VISIBLE: &[&str] = &[
    "Name",
    "Description",
    "ID",
    "Protocol",
    "API endpoint type",
    "Created",
    "Security policy",
    "API status",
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
    ("API key source", "column.apig.api.api_key_source"),
    (
        "Endpoint access mode",
        "column.apig.api.endpoint_access_mode",
    ),
    ("Default endpoint", "column.apig.api.default_endpoint"),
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

/// `Active`, or `Inactive` once the default execute-api endpoint is disabled.
fn default_endpoint(api: &RestApi) -> String {
    if api.disable_execute_api_endpoint {
        "Inactive"
    } else {
        "Active"
    }
    .into()
}

/// The Details pane of an entered API, from its row: the list reads
/// everything it shows, so no further call is made.
pub(crate) fn fields(api: &RestApi) -> Vec<(&'static str, String)> {
    use crate::spec_table::value;
    let rest = api.protocol_type.eq_ignore_ascii_case("REST");
    let list = |items: &[String]| value(&items.join(", "));
    vec![
        ("API ID", value(&api.id)),
        ("Name", value(&api.name)),
        ("Description", value(&api.description)),
        ("Protocol", value(&protocol(api))),
        ("API endpoint type", value(&endpoint_type(api))),
        (
            "IP address type",
            value(&crate::ui::words::sentence(&api.ip_address_type)),
        ),
        ("API endpoint", value(&api.api_endpoint)),
        ("Created", value(&time(&api.created_date))),
        (
            "API key source",
            value(&crate::ui::words::sentence(&api.api_key_source)),
        ),
        ("Default endpoint", default_endpoint(api)),
        ("Security policy", value(&api.security_policy)),
        (
            "Endpoint access mode",
            value(&crate::ui::words::sentence(&api.endpoint_access_mode)),
        ),
        ("API status", value(&api_status(api))),
        ("Binary media types", list(&api.binary_media_types)),
        (
            "Minimum compression size",
            value(&crate::ui::number::unit(
                api.minimum_compression_size.filter(|_| rest),
                "bytes",
            )),
        ),
        (
            "Route selection expression",
            value(&api.route_selection_expression),
        ),
        ("CORS allowed origins", list(&api.cors_allow_origins)),
        ("Version", value(&api.version)),
        ("Warnings", list(&api.warnings)),
        (
            "Tags",
            value(
                &api.tags
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
        ),
    ]
}

fn time(value: &str) -> String {
    if value.is_empty() {
        String::new()
    } else {
        format_iso_timestamp(value)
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
        assert_eq!(COLUMNS.len(), 11);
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
    fn the_details_pane_reads_the_row_and_hides_nothing_it_has() {
        let mut http = api("HTTP");
        http.api_endpoint = "https://h1.execute-api.us-east-1.amazonaws.com".into();
        http.route_selection_expression = "$request.method $request.path".into();
        http.cors_allow_origins = vec!["https://a.example".into()];
        http.tags = vec![("env".into(), "prod".into()), ("team".into(), "web".into())];
        http.disable_execute_api_endpoint = true;
        let shown: std::collections::HashMap<_, _> = fields(&http).into_iter().collect();
        assert_eq!(shown["API ID"], "test");
        assert_eq!(shown["Default endpoint"], "Inactive");
        assert_eq!(shown["CORS allowed origins"], "https://a.example");
        assert_eq!(shown["Tags"], "env=prod, team=web");
        assert_eq!(shown["Minimum compression size"], "-");
        assert_eq!(shown["Version"], "-");
        let mut rest = api("REST");
        rest.minimum_compression_size = Some(1024);
        rest.api_key_source = "HEADER".into();
        rest.endpoint_access_mode = "STRICT".into();
        let shown: std::collections::HashMap<_, _> = fields(&rest).into_iter().collect();
        assert_eq!(shown["Minimum compression size"], "1024 bytes");
        assert_eq!(shown["API key source"], "Header");
        assert_eq!(shown["Endpoint access mode"], "Strict");
        assert_eq!(cell("Default endpoint", &rest), "Active");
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
