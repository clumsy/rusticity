use super::*;
use aws_smithy_http_client::test_util::infallible_client_fn;

fn client() -> ApiGatewayClient {
    let http = infallible_client_fn(|request| {
        let body = match request.uri().path() {
            // API Gateway v1 names its collections `item`.
            "/restapis" => serde_json::json!({"item": [
                {"id": "a1", "name": "orders", "apiStatus": "UPDATING",
                 "endpointConfiguration": {"types": ["REGIONAL"]},
                 "securityPolicy": "TLS_1_2", "version": "v3",
                 "tags": {"team": "web", "env": "prod"},
                 "binaryMediaTypes": ["image/png"], "minimumCompressionSize": 1024,
                 "endpointAccessMode": "STRICT"},
                {"id": "a2", "name": "legacy"},
            ]}),
            "/v2/apis" => serde_json::json!({"items": [
                {"apiId": "h1", "name": "web", "protocolType": "HTTP",
                 "routeSelectionExpression": "$request.method $request.path",
                 "apiEndpoint": "https://h1.execute-api.us-east-1.amazonaws.com",
                 "corsConfiguration": {"allowOrigins": ["https://a.example"]},
                 "ipAddressType": "dualstack", "version": "1"},
            ]}),
            "/v2/apis/h1/routes" => serde_json::json!({"items": [
                {"routeId": "r1", "routeKey": "GET /x", "target": "integrations/i1",
                 "apiKeyRequired": true, "authorizerId": "az1",
                 "authorizationScopes": ["read"], "operationName": "getX",
                 "apiGatewayManaged": false},
            ]}),
            path => panic!("unexpected {path}"),
        };
        http::Response::builder()
            .status(200)
            .header("content-type", "application/json")
            .body(body.to_string().into_bytes())
            .unwrap()
    });
    let sdk = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_apigateway::config::SharedCredentialsProvider::new(
            aws_sdk_apigateway::config::Credentials::new("test", "test", None, None, "test"),
        ))
        .retry_config(aws_config::retry::RetryConfig::disabled())
        .http_client(http)
        .build();
    ApiGatewayClient::new(AwsConfig::from_sdk_config(sdk, "us-east-1", "123456789012"))
}

#[tokio::test]
async fn api_status_is_the_one_get_rest_apis_returns() {
    let apis = client().list_rest_apis().await.unwrap();
    let status: Vec<_> = apis
        .iter()
        .map(|api| (api.id.as_str(), api.status.as_str()))
        .collect();
    // Never a made-up AVAILABLE: none read stays none, and GetApis
    // returns no status for HTTP and WebSocket APIs.
    assert_eq!(status, [("a1", "UPDATING"), ("a2", ""), ("h1", "")]);
    assert_eq!(apis[0].security_policy, "TLS_1_2");
}

#[tokio::test]
async fn the_list_carries_the_details_of_each_api() {
    let apis = client().list_rest_apis().await.unwrap();
    assert_eq!(apis[0].version, "v3");
    assert_eq!(
        apis[0].tags,
        [("env".into(), "prod".into()), ("team".into(), "web".into())]
    );
    assert_eq!(apis[0].binary_media_types, ["image/png"]);
    assert_eq!(apis[0].minimum_compression_size, Some(1024));
    assert_eq!(apis[0].endpoint_access_mode, "STRICT");
    assert_eq!(apis[1].minimum_compression_size, None);
    let http = &apis[2];
    assert_eq!(
        http.api_endpoint,
        "https://h1.execute-api.us-east-1.amazonaws.com"
    );
    assert_eq!(http.cors_allow_origins, ["https://a.example"]);
    assert_eq!(
        http.route_selection_expression,
        "$request.method $request.path"
    );
    assert_eq!(http.ip_address_type, "dualstack");
}

#[tokio::test]
async fn a_route_carries_its_authorizer_scopes_and_operation() {
    let routes = client().list_routes("h1").await.unwrap();
    let route = &routes[0];
    assert_eq!(route.authorizer_id, "az1");
    assert_eq!(route.authorization_scopes, ["read"]);
    assert_eq!(route.operation_name, "getX");
    assert_eq!(route.api_gateway_managed, Some(false));
    assert!(route.api_key_required);
}
