use crate::ui::table::Column as TableColumn;
use crate::ui::tree::TreeItem;
use ratatui::prelude::*;

#[derive(Debug, Clone, Default)]
pub struct Route {
    pub route_id: String,
    pub route_key: String,
    pub target: String,
    pub authorization_type: String,
    pub api_key_required: bool,
    pub display_name: String,
    pub arn: String,
    pub authorizer_id: String,
    pub authorization_scopes: Vec<String>,
    pub operation_name: String,
    pub api_gateway_managed: Option<bool>,
}

impl TreeItem for Route {
    fn id(&self) -> &str {
        &self.route_key
    }

    fn display_name(&self) -> &str {
        &self.display_name
    }

    fn is_expandable(&self) -> bool {
        // Virtual parent nodes (empty target) are expandable
        // They're created specifically to hold children
        self.target.is_empty()
    }

    fn icon(&self) -> &str {
        if self.route_key == "$default"
            || self.route_key == "$connect"
            || self.route_key == "$disconnect"
        {
            "🔌" // WebSocket special routes
        } else {
            "" // No icon, use tree expand/collapse indicators
        }
    }

    fn headers() -> Vec<String> {
        Column::all()
            .iter()
            .map(|c| c.name().into_owned())
            .collect()
    }

    fn cell(&self, header: &str) -> String {
        Column::all()
            .iter()
            .find(|c| c.name() == header)
            .map(|c| c.render(self).0)
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Column {
    RouteKey,
    RouteId,
    Arn,
    AuthorizationType,
    Target,
    ApiKeyRequired,
    Authorizer,
    AuthorizationScopes,
    OperationName,
    ApiGatewayManaged,
}

impl Column {
    const ID_ROUTE_KEY: &'static str = "route_key";
    const ID_ROUTE_ID: &'static str = "route_id";
    const ID_ARN: &'static str = "arn";
    const ID_AUTHORIZATION_TYPE: &'static str = "authorization_type";
    const ID_TARGET: &'static str = "target";
    const ID_API_KEY_REQUIRED: &'static str = "api_key_required";
    const ID_AUTHORIZER: &'static str = "authorizer";
    const ID_AUTHORIZATION_SCOPES: &'static str = "authorization_scopes";
    const ID_OPERATION_NAME: &'static str = "operation_name";
    const ID_API_GATEWAY_MANAGED: &'static str = "api_gateway_managed";

    pub const fn id(&self) -> &'static str {
        match self {
            Column::RouteKey => Self::ID_ROUTE_KEY,
            Column::RouteId => Self::ID_ROUTE_ID,
            Column::Arn => Self::ID_ARN,
            Column::AuthorizationType => Self::ID_AUTHORIZATION_TYPE,
            Column::Target => Self::ID_TARGET,
            Column::ApiKeyRequired => Self::ID_API_KEY_REQUIRED,
            Column::Authorizer => Self::ID_AUTHORIZER,
            Column::AuthorizationScopes => Self::ID_AUTHORIZATION_SCOPES,
            Column::OperationName => Self::ID_OPERATION_NAME,
            Column::ApiGatewayManaged => Self::ID_API_GATEWAY_MANAGED,
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            Self::ID_ROUTE_KEY => Some(Column::RouteKey),
            Self::ID_ROUTE_ID => Some(Column::RouteId),
            Self::ID_ARN => Some(Column::Arn),
            Self::ID_AUTHORIZATION_TYPE => Some(Column::AuthorizationType),
            Self::ID_TARGET => Some(Column::Target),
            Self::ID_API_KEY_REQUIRED => Some(Column::ApiKeyRequired),
            Self::ID_AUTHORIZER => Some(Column::Authorizer),
            Self::ID_AUTHORIZATION_SCOPES => Some(Column::AuthorizationScopes),
            Self::ID_OPERATION_NAME => Some(Column::OperationName),
            Self::ID_API_GATEWAY_MANAGED => Some(Column::ApiGatewayManaged),
            _ => None,
        }
    }

    pub const fn all() -> [Column; 10] {
        [
            Column::RouteKey,
            Column::RouteId,
            Column::Arn,
            Column::AuthorizationType,
            Column::Target,
            Column::ApiKeyRequired,
            Column::Authorizer,
            Column::AuthorizationScopes,
            Column::OperationName,
            Column::ApiGatewayManaged,
        ]
    }

    /// The columns a new tab shows; the rest are in preferences.
    pub fn default_visible() -> Vec<&'static str> {
        Self::all().iter().take(5).map(|c| c.id()).collect()
    }
}

impl TableColumn<Route> for Column {
    fn name(&self) -> std::borrow::Cow<'_, str> {
        match self {
            Column::RouteKey => "Route".into(),
            Column::RouteId => "ID".into(),
            Column::Arn => "ARN".into(),
            Column::AuthorizationType => "Authorization".into(),
            Column::Target => "Integration".into(),
            Column::ApiKeyRequired => "API key required".into(),
            Column::Authorizer => "Authorizer".into(),
            Column::AuthorizationScopes => "Authorization scopes".into(),
            Column::OperationName => "Operation name".into(),
            Column::ApiGatewayManaged => "API Gateway managed".into(),
        }
    }

    fn width(&self) -> u16 {
        match self {
            Column::RouteKey => 30,
            Column::RouteId => 15,
            Column::Arn => 50,
            Column::AuthorizationType => 15,
            Column::Target => 30,
            Column::ApiKeyRequired => 18,
            Column::Authorizer => 15,
            Column::AuthorizationScopes => 25,
            Column::OperationName => 25,
            Column::ApiGatewayManaged => 21,
        }
    }

    fn render(&self, item: &Route) -> (String, Style) {
        let text = match self {
            Column::RouteKey => item.route_key.clone(),
            Column::RouteId => item.route_id.clone(),
            Column::Arn => item.arn.clone(),
            Column::AuthorizationType => item.authorization_type.clone(),
            Column::Target => item.target.clone(),
            // A virtual parent node is no route: its cells stay empty.
            _ if item.route_id.is_empty() => String::new(),
            Column::ApiKeyRequired => crate::ui::flag::yes_no(Some(item.api_key_required)),
            Column::Authorizer => item.authorizer_id.clone(),
            Column::AuthorizationScopes => item.authorization_scopes.join(", "),
            Column::OperationName => item.operation_name.clone(),
            Column::ApiGatewayManaged => crate::ui::flag::yes_no(item.api_gateway_managed),
        };
        (text, Style::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_route_columns_read_each_field_and_a_virtual_parent_none() {
        let route = Route {
            route_id: "r1".into(),
            route_key: "GET /x".into(),
            target: "integrations/i1".into(),
            api_key_required: true,
            authorizer_id: "az1".into(),
            authorization_scopes: vec!["read".into(), "write".into()],
            operation_name: "getX".into(),
            api_gateway_managed: Some(false),
            ..Default::default()
        };
        let cells: Vec<String> = Column::all()
            .iter()
            .skip(5)
            .map(|c| c.render(&route).0)
            .collect();
        assert_eq!(cells, ["Yes", "az1", "read, write", "getX", "No"]);
        let virtual_parent = Route {
            route_key: "/v1".into(),
            ..Default::default()
        };
        for column in Column::all().iter().skip(5) {
            assert_eq!(column.render(&virtual_parent).0, "", "{}", column.name());
        }
        let hidden: Vec<_> = Column::all()
            .iter()
            .filter(|c| !Column::default_visible().contains(&c.id()))
            .map(|c| c.name().into_owned())
            .collect();
        assert_eq!(hidden.len(), 5, "preferences only: {hidden:?}");
    }

    #[test]
    fn test_route_tree_item_id() {
        let route = Route {
            route_id: "abc123".to_string(),
            route_key: "/api/users".to_string(),
            target: "integration1".to_string(),
            authorization_type: "NONE".to_string(),
            api_key_required: false,
            display_name: String::new(),
            arn: String::new(),
            ..Default::default()
        };
        assert_eq!(route.id(), "/api/users");
    }

    #[test]
    fn test_route_tree_item_display_name() {
        let route = Route {
            route_id: "abc123".to_string(),
            route_key: "/api/users/{id}".to_string(),
            target: "integration1".to_string(),
            authorization_type: "NONE".to_string(),
            api_key_required: false,
            display_name: "/api/users/{id}".to_string(),
            arn: String::new(),
            ..Default::default()
        };
        assert_eq!(route.display_name(), "/api/users/{id}");
    }

    #[test]
    fn test_route_is_expandable() {
        // Virtual parent (empty target) is expandable
        let virtual_parent = Route {
            route_id: "virtual_/v1".to_string(),
            route_key: "/v1".to_string(),
            target: String::new(),
            authorization_type: String::new(),
            api_key_required: false,
            display_name: String::new(),
            arn: String::new(),
            ..Default::default()
        };
        assert!(virtual_parent.is_expandable());

        // Real routes (with target) are not expandable
        let real_route = Route {
            route_id: "1".to_string(),
            route_key: "/api/users".to_string(),
            target: "int1".to_string(),
            authorization_type: "NONE".to_string(),
            api_key_required: false,
            display_name: String::new(),
            arn: String::new(),
            ..Default::default()
        };
        assert!(!real_route.is_expandable());
    }

    #[test]
    fn test_route_icons() {
        let websocket_default = Route {
            route_id: "3".to_string(),
            route_key: "$default".to_string(),
            target: "int3".to_string(),
            authorization_type: "NONE".to_string(),
            api_key_required: false,
            display_name: String::new(),
            arn: String::new(),
            ..Default::default()
        };
        assert_eq!(websocket_default.icon(), "🔌");

        let websocket_connect = Route {
            route_id: "4".to_string(),
            route_key: "$connect".to_string(),
            target: "int4".to_string(),
            authorization_type: "NONE".to_string(),
            api_key_required: false,
            display_name: String::new(),
            arn: String::new(),
            ..Default::default()
        };
        assert_eq!(websocket_connect.icon(), "🔌");

        // Regular routes have no icon
        let regular_route = Route {
            route_id: "1".to_string(),
            route_key: "/api/users".to_string(),
            target: "int1".to_string(),
            authorization_type: "NONE".to_string(),
            api_key_required: false,
            display_name: String::new(),
            arn: String::new(),
            ..Default::default()
        };
        assert_eq!(regular_route.icon(), "");
    }

    #[test]
    fn test_build_route_hierarchy_flat() {
        use crate::ui::apig::build_route_hierarchy;

        let routes = vec![
            Route {
                route_id: "1".to_string(),
                route_key: "/users".to_string(),
                target: "int1".to_string(),
                authorization_type: "NONE".to_string(),
                api_key_required: false,
                display_name: String::new(),
                arn: String::new(),
                ..Default::default()
            },
            Route {
                route_id: "2".to_string(),
                route_key: "/health".to_string(),
                target: "int2".to_string(),
                authorization_type: "NONE".to_string(),
                api_key_required: false,
                display_name: String::new(),
                arn: String::new(),
                ..Default::default()
            },
        ];

        let (root, children) = build_route_hierarchy(routes);
        assert_eq!(root.len(), 2);
        assert!(children.is_empty());
    }

    #[test]
    fn test_build_route_hierarchy_nested() {
        use crate::ui::apig::build_route_hierarchy;

        let routes = vec![
            Route {
                route_id: "1".to_string(),
                route_key: "/api/users".to_string(),
                target: "int1".to_string(),
                authorization_type: "NONE".to_string(),
                api_key_required: false,
                display_name: String::new(),
                arn: String::new(),
                ..Default::default()
            },
            Route {
                route_id: "2".to_string(),
                route_key: "/api/users/{id}".to_string(),
                target: "int2".to_string(),
                authorization_type: "NONE".to_string(),
                api_key_required: false,
                display_name: String::new(),
                arn: String::new(),
                ..Default::default()
            },
        ];

        let (root, children) = build_route_hierarchy(routes);
        // Virtual /api parent created at root
        assert_eq!(root.len(), 1);
        assert_eq!(root[0].route_key, "/api");

        // /api has /api/users as child
        assert!(children.contains_key("/api"));
        assert_eq!(children.get("/api").unwrap().len(), 1);
        assert_eq!(children.get("/api").unwrap()[0].route_key, "/api/users");

        // /api/users has /api/users/{id} as child
        assert!(children.contains_key("/api/users"));
        assert_eq!(children.get("/api/users").unwrap().len(), 1);
    }

    #[test]
    fn test_build_route_hierarchy_websocket() {
        use crate::ui::apig::build_route_hierarchy;

        let routes = vec![
            Route {
                route_id: "1".to_string(),
                route_key: "$default".to_string(),
                target: "int1".to_string(),
                authorization_type: "NONE".to_string(),
                api_key_required: false,
                display_name: String::new(),
                arn: String::new(),
                ..Default::default()
            },
            Route {
                route_id: "2".to_string(),
                route_key: "$connect".to_string(),
                target: "int2".to_string(),
                authorization_type: "NONE".to_string(),
                api_key_required: false,
                display_name: String::new(),
                arn: String::new(),
                ..Default::default()
            },
            Route {
                route_id: "3".to_string(),
                route_key: "/users".to_string(),
                target: "int3".to_string(),
                authorization_type: "NONE".to_string(),
                api_key_required: false,
                display_name: String::new(),
                arn: String::new(),
                ..Default::default()
            },
        ];

        let (root, children) = build_route_hierarchy(routes);
        assert_eq!(root.len(), 3);
        assert!(children.is_empty());
    }
}
