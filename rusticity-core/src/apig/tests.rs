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
            "/restapis/a1/stages" => serde_json::json!({"item": [
                {"stageName": "prod", "deploymentId": "d1", "cacheClusterEnabled": true,
                 "tracingEnabled": false, "createdDate": 1767225600}]}),
            "/restapis/a1/deployments" => serde_json::json!({"item": [
                {"id": "d1", "description": "first", "createdDate": 1767225600}]}),
            "/restapis/a1/authorizers" => serde_json::json!({"item": [
                {"id": "z1", "name": "cognito", "type": "COGNITO_USER_POOLS",
                 "providerARNs": ["arn:aws:cognito-idp:us-east-1:123456789012:userpool/p"],
                 "identitySource": "method.request.header.Authorization",
                 "authorizerResultTtlInSeconds": 300}]}),
            "/restapis/a1/models" => serde_json::json!({"item": [
                {"id": "m1", "name": "Empty", "contentType": "application/json", "schema": "{}"}]}),
            "/restapis/a1/gatewayresponses" => serde_json::json!({"item": [
                {"responseType": "DEFAULT_4XX", "statusCode": "400", "defaultResponse": true,
                 "responseTemplates": {"a": "secret"}}]}),
            "/v2/apis/h1/stages" => serde_json::json!({"items": [
                {"stageName": "$default", "autoDeploy": true, "deploymentId": "hd1"}]}),
            "/v2/apis/h1/deployments" => serde_json::json!({"items": [
                {"deploymentId": "hd1", "autoDeployed": true, "deploymentStatus": "DEPLOYED"}]}),
            "/v2/apis/h1/authorizers" => serde_json::json!({"items": [
                {"authorizerId": "ha", "name": "jwt", "authorizerType": "JWT",
                 "identitySource": ["$request.header.Authorization"],
                 "jwtConfiguration": {"issuer": "https://issuer.example", "audience": ["a"]}}]}),
            "/v2/apis/h1/integrations" => serde_json::json!({"items": [
                {"integrationId": "i1", "integrationType": "AWS_PROXY",
                 "integrationUri": "arn:aws:lambda:us-east-1:123456789012:function:f",
                 "payloadFormatVersion": "2.0", "timeoutInMillis": 30000}]}),
            "/v2/apis/h1/models" => serde_json::json!({"items": [
                {"modelId": "hm", "name": "Pet", "contentType": "application/json"}]}),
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

#[tokio::test]
async fn a_rest_api_reads_its_stages_deployments_authorizers_models_and_gateway_responses() {
    let extras = client().api_extras("a1", true, "").await;
    let stage = &extras.stages.unwrap()[0];
    assert_eq!(stage.name, "prod");
    assert_eq!(
        stage.invoke_url,
        "https://a1.execute-api.us-east-1.amazonaws.com/prod"
    );
    assert_eq!(
        (stage.cache_cluster, stage.tracing),
        (Some(true), Some(false))
    );
    assert_eq!(extras.deployments.unwrap()[0].description, "first");
    let authorizer = &extras.authorizers.unwrap()[0];
    assert_eq!(authorizer.kind, "COGNITO_USER_POOLS");
    assert_eq!(authorizer.ttl_seconds, Some(300));
    assert!(authorizer.providers.contains("userpool/p"));
    assert_eq!(extras.models.unwrap()[0].content_type, "application/json");
    let response = &extras.gateway_responses.unwrap()[0];
    assert_eq!(response.status_code, "400");
    assert!(response.default_response);
    assert!(extras.integrations.unwrap().is_empty(), "REST has none");
}

#[tokio::test]
async fn an_http_api_reads_its_stages_deployments_authorizers_integrations_and_models() {
    let extras = client()
        .api_extras(
            "h1",
            false,
            "https://h1.execute-api.us-east-1.amazonaws.com",
        )
        .await;
    let stage = &extras.stages.unwrap()[0];
    assert_eq!(
        stage.invoke_url, "https://h1.execute-api.us-east-1.amazonaws.com",
        "$default sits at the endpoint"
    );
    assert_eq!(stage.auto_deploy, Some(true));
    let deployment = &extras.deployments.unwrap()[0];
    assert_eq!(
        (deployment.auto_deployed, deployment.status.as_str()),
        (Some(true), "DEPLOYED")
    );
    let authorizer = &extras.authorizers.unwrap()[0];
    assert_eq!(authorizer.providers, "https://issuer.example");
    assert_eq!(authorizer.identity_source, "$request.header.Authorization");
    let integration = &extras.integrations.unwrap()[0];
    assert_eq!(integration.kind, "AWS_PROXY");
    assert_eq!(integration.timeout_ms, Some(30000));
    assert_eq!(extras.models.unwrap()[0].name, "Pet");
    assert!(
        extras.gateway_responses.unwrap().is_empty(),
        "HTTP has none"
    );
}
