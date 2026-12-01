use crate::common::ColumnId;
use crate::ui::table::Column as TableColumn;
use ratatui::style::Style;

#[derive(Debug, Clone)]
pub struct EventResource {
    pub resource_type: String,
    pub resource_name: String,
}

/// The columns of an event resource. The console AWS Config resource
/// timeline column is a link, not a value, so it is not shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EventResourceColumn {
    ResourceType,
    ResourceName,
}

impl EventResourceColumn {
    const ID_RESOURCE_TYPE: &'static str = "column.cloudtrail.resource.resource_type";
    const ID_RESOURCE_NAME: &'static str = "column.cloudtrail.resource.resource_name";

    pub fn id(&self) -> ColumnId {
        match self {
            Self::ResourceType => Self::ID_RESOURCE_TYPE,
            Self::ResourceName => Self::ID_RESOURCE_NAME,
        }
    }

    pub fn from_id(id: &ColumnId) -> Option<Self> {
        match *id {
            Self::ID_RESOURCE_TYPE => Some(Self::ResourceType),
            Self::ID_RESOURCE_NAME => Some(Self::ResourceName),
            _ => None,
        }
    }

    pub fn ids() -> Vec<ColumnId> {
        vec![Self::ID_RESOURCE_TYPE, Self::ID_RESOURCE_NAME]
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::ResourceType => "Resource type",
            Self::ResourceName => "Resource name",
        }
    }

    pub fn width(&self) -> u16 {
        match self {
            Self::ResourceType => 30,
            Self::ResourceName => 50,
        }
    }
}

impl TableColumn<EventResource> for EventResourceColumn {
    fn name(&self) -> std::borrow::Cow<'_, str> {
        self.name().into()
    }

    fn width(&self) -> u16 {
        self.width()
    }

    fn render(&self, resource: &EventResource) -> (String, Style) {
        let value = match self {
            Self::ResourceType => resource.resource_type.clone(),
            Self::ResourceName => resource.resource_name.clone(),
        };
        (value, Style::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_column_ids_have_correct_prefix() {
        for id in EventResourceColumn::ids() {
            assert!(id.starts_with("column.cloudtrail.resource."));
        }
    }

    #[test]
    fn test_all_columns_count() {
        assert_eq!(EventResourceColumn::ids().len(), 2);
    }

    #[test]
    fn test_column_from_id() {
        assert_eq!(
            EventResourceColumn::from_id(&EventResourceColumn::ID_RESOURCE_TYPE),
            Some(EventResourceColumn::ResourceType)
        );
        assert_eq!(
            EventResourceColumn::from_id(&EventResourceColumn::ID_RESOURCE_NAME),
            Some(EventResourceColumn::ResourceName)
        );
        assert_eq!(
            EventResourceColumn::from_id(&"column.cloudtrail.resource.timeline"),
            None,
            "the timeline is a console link, not a column"
        );
        assert_eq!(EventResourceColumn::from_id(&"invalid"), None);
    }
}
