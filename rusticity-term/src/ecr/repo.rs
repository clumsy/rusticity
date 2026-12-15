use crate::common::translate_column;
use crate::common::{format_iso_timestamp, ColumnId, UTC_TIMESTAMP_WIDTH};
use crate::ui::table::Column as TableColumn;
use ratatui::prelude::*;
use std::collections::HashMap;

pub fn init(i18n: &mut HashMap<String, String>) {
    for col in Column::all() {
        i18n.entry(col.id().to_string())
            .or_insert_with(|| col.default_name().to_string());
    }
}

#[derive(Debug, Clone, Default)]
pub struct Repository {
    pub name: String,
    pub arn: String,
    pub scan_on_push: Option<bool>,
    pub uri: String,
    pub created_at: String,
    pub tag_immutability: String,
    pub encryption_type: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Column {
    Name,
    Uri,
    CreatedAt,
    TagImmutability,
    EncryptionType,
    Arn,
    ScanOnPush,
}

impl Column {
    const ID_NAME: &'static str = "column.ecr.repo.name";
    const ID_URI: &'static str = "column.ecr.repo.uri";
    const ID_CREATED_AT: &'static str = "column.ecr.repo.created_at";
    const ID_TAG_IMMUTABILITY: &'static str = "column.ecr.repo.tag_immutability";
    const ID_ENCRYPTION_TYPE: &'static str = "column.ecr.repo.encryption_type";

    const ID_ARN: &'static str = "column.ecr.repo.arn";
    const ID_SCAN_ON_PUSH: &'static str = "column.ecr.repo.scan_on_push";

    pub const fn id(&self) -> &'static str {
        match self {
            Column::Name => Self::ID_NAME,
            Column::Uri => Self::ID_URI,
            Column::CreatedAt => Self::ID_CREATED_AT,
            Column::TagImmutability => Self::ID_TAG_IMMUTABILITY,
            Column::EncryptionType => Self::ID_ENCRYPTION_TYPE,
            Column::Arn => Self::ID_ARN,
            Column::ScanOnPush => Self::ID_SCAN_ON_PUSH,
        }
    }

    pub const fn default_name(&self) -> &'static str {
        match self {
            Column::Name => "Repository name",
            Column::Uri => "URI",
            Column::CreatedAt => "Created at",
            Column::TagImmutability => "Tag immutability",
            Column::EncryptionType => "Encryption type",
            Column::Arn => "ARN",
            Column::ScanOnPush => "Scan on push",
        }
    }

    pub const fn all() -> [Column; 7] {
        [
            Column::Name,
            Column::Uri,
            Column::CreatedAt,
            Column::TagImmutability,
            Column::EncryptionType,
            Column::Arn,
            Column::ScanOnPush,
        ]
    }

    pub fn ids() -> Vec<ColumnId> {
        Self::all().iter().map(|c| c.id()).collect()
    }

    /// The columns shown until Preferences changes them, as the console shows.
    pub fn shown() -> Vec<ColumnId> {
        Self::ids().into_iter().take(5).collect()
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            Self::ID_NAME => Some(Column::Name),
            Self::ID_URI => Some(Column::Uri),
            Self::ID_CREATED_AT => Some(Column::CreatedAt),
            Self::ID_TAG_IMMUTABILITY => Some(Column::TagImmutability),
            Self::ID_ENCRYPTION_TYPE => Some(Column::EncryptionType),
            Self::ID_ARN => Some(Column::Arn),
            Self::ID_SCAN_ON_PUSH => Some(Column::ScanOnPush),
            _ => None,
        }
    }

    pub fn name(&self) -> String {
        translate_column(self.id(), self.default_name())
    }
}

impl TableColumn<Repository> for Column {
    fn name(&self) -> std::borrow::Cow<'_, str> {
        translate_column(self.id(), self.default_name()).into()
    }

    fn width(&self) -> u16 {
        let translated = translate_column(self.id(), self.default_name());
        translated.len().max(match self {
            Column::Name => 30,
            Column::Uri => 50,
            Column::CreatedAt => UTC_TIMESTAMP_WIDTH as usize,
            Column::TagImmutability => 18,
            Column::EncryptionType => 18,
            Column::Arn => 60,
            Column::ScanOnPush => 14,
        }) as u16
    }

    fn render(&self, item: &Repository) -> (String, Style) {
        let text = match self {
            Column::Name => item.name.clone(),
            Column::Uri => item.uri.clone(),
            Column::CreatedAt => format_iso_timestamp(&item.created_at),
            Column::TagImmutability => item.tag_immutability.clone(),
            Column::EncryptionType => match item.encryption_type.as_str() {
                "AES256" => "AES-256".to_string(),
                "KMS" => "KMS".to_string(),
                other => other.to_string(),
            },
            Column::Arn => item.arn.clone(),
            Column::ScanOnPush => crate::ui::flag::enabled(item.scan_on_push),
        };
        (text, Style::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_console_columns_show_first_and_the_rest_wait_in_preferences() {
        assert_eq!(Column::shown().len(), 5);
        assert_eq!(Column::ids().len(), 7);
        let row = Repository {
            arn: "arn:aws:ecr:us-east-1:1:repository/web".into(),
            scan_on_push: Some(true),
            ..Default::default()
        };
        assert_eq!(Column::ScanOnPush.render(&row).0, "Enabled");
        assert_eq!(Column::Arn.render(&row).0, row.arn);
        assert_eq!(Column::ScanOnPush.render(&Repository::default()).0, "");
    }

    #[test]
    fn test_column_ids_have_correct_prefix() {
        for col in Column::all() {
            assert!(
                col.id().starts_with("column.ecr.repo."),
                "Column ID '{}' should start with 'column.ecr.repo.'",
                col.id()
            );
        }
    }
}
