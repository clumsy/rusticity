pub mod acm;
pub mod ami;
pub mod apig;
pub mod app;
pub mod apprunner;
pub mod appsync;
mod async_read;
pub mod athena;
pub mod autoscaling;
pub mod aws;
pub mod aws_context;
pub mod batch;
pub mod bedrock;
pub mod bookmarks;
pub mod cfn;
pub mod cli_command;
pub mod cli_output;
pub mod clipboard;
pub mod cloudfront;
pub mod cloudtrail;
pub mod codeartifact;
pub mod codebuild;
pub mod codecommit;
pub mod codeconnections;
pub mod codedeploy;
pub mod codepipeline;
pub mod cognito;
mod column_filter;
pub mod common;
pub mod config_timeline;
mod console;
pub mod cw;
pub mod dynamodb;
pub mod ebs;
pub mod ec2;
pub mod ecr;
pub mod ecs;
pub mod efs;
pub mod eks;
pub mod elasticache;
pub mod elb;
pub mod emr;
pub mod event;
pub mod eventbridge;
pub mod finder;
pub mod firehose;
pub mod fsx;
pub mod glue;
pub mod guardduty;
pub mod hyperpod;
pub mod iam;
pub mod inventory;
mod inventory_read;
pub mod keymap;
pub mod kinesis;
pub mod kms;
pub mod lambda;
pub(crate) mod list_read;
mod more;
pub mod mq;
pub mod msk;
pub mod opensearch;
pub mod organizations;
pub mod picker;
pub mod preferences;
pub mod rds;
pub mod redshift;
pub mod resource_explorer;
pub mod route53;
pub mod s3;
pub mod sagemaker;
pub mod secretsmanager;
pub mod securityhub;
pub mod ses;
pub mod session;
pub mod snapshots;
pub mod sns;
pub mod sort;
pub(crate) mod spec_table;
pub mod sqs;
pub mod ssm;
pub mod stepfunctions;
pub mod tab_runtime;
pub mod table;
pub mod tags;
pub mod text_viewer;
pub mod ui;
pub mod vpc;
pub mod waf;

pub use app::{
    App, DetailTab, EventColumn, EventFilterFocus, LogGroupColumn, Service, StreamSort, ViewMode,
};
pub use cw::insights::{DateRangeType, InsightsFocus, InsightsState, QueryLanguage, TimeUnit};
use std::collections::HashMap;

/// Initialize all services (i18n, etc.)
pub fn init() {
    // Load column customizations from config.toml
    let mut i18n = HashMap::new();
    if let Some(home) = std::env::var_os("HOME") {
        let config_path = std::path::Path::new(&home)
            .join(".config")
            .join("rusticity")
            .join("config.toml");

        if let Ok(contents) = std::fs::read_to_string(&config_path) {
            if let Ok(toml_map) = contents.parse::<toml::Table>() {
                if let Some(columns_section) = toml_map.get("columns").and_then(|v| v.as_table()) {
                    flatten_toml(columns_section, "column", &mut i18n);
                }
            }
        }
    }

    // Initialize each service to populate their column defaults
    apig::init(&mut i18n);
    lambda::init(&mut i18n);
    ec2::init(&mut i18n);
    ecr::init(&mut i18n);
    efs::init(&mut i18n);
    fsx::init(&mut i18n);
    dynamodb::init(&mut i18n);
    rds::init(&mut i18n);
    vpc::init(&mut i18n);
    s3::init(&mut i18n);
    cw::init(&mut i18n);
    secretsmanager::init(&mut i18n);
    acm::init(&mut i18n);
    stepfunctions::init(&mut i18n);
    sns::init(&mut i18n);
    sqs::init(&mut i18n);
    cfn::init(&mut i18n);
    cloudtrail::init(&mut i18n);
    iam::init(&mut i18n);
    kms::init(&mut i18n);

    // Set shared i18n map after all defaults are added
    common::set_i18n(i18n);
}

fn flatten_toml(
    table: &toml::Table,
    prefix: &str,
    map: &mut std::collections::HashMap<String, String>,
) {
    for (key, value) in table {
        let full_key = format!("{}.{}", prefix, key);
        match value {
            toml::Value::String(s) => {
                map.insert(full_key, s.clone());
            }
            toml::Value::Table(t) => {
                flatten_toml(t, &full_key, map);
            }
            _ => {}
        }
    }
}

pub use event::EventHandler;
pub use session::Session;

#[cfg(test)]
mod config_tests {
    use super::*;

    #[test]
    fn toml_column_overrides_preserve_nested_unicode_and_quoted_keys() {
        let config: toml::Table = r#"
            [columns.lambda.function]
            name = "Function Name"
            description = "説明"
            [columns.dynamodb.table]
            "partition_key" = "Order identifier"
            ignored_number = 3
        "#
        .parse()
        .unwrap();
        let mut overrides = HashMap::new();
        flatten_toml(
            config["columns"].as_table().unwrap(),
            "column",
            &mut overrides,
        );
        assert_eq!(overrides.len(), 3);
        assert_eq!(overrides["column.lambda.function.name"], "Function Name");
        assert_eq!(overrides["column.lambda.function.description"], "説明");
        assert_eq!(
            overrides["column.dynamodb.table.partition_key"],
            "Order identifier"
        );
        // Service defaults must not replace user customizations.
        dynamodb::init(&mut overrides);
        assert_eq!(
            overrides["column.dynamodb.table.partition_key"],
            "Order identifier"
        );
    }

    #[test]
    fn malformed_toml_still_returns_an_error() {
        assert!("[columns\nname =".parse::<toml::Table>().is_err());
    }
}

#[cfg(test)]
mod sort_tests;
