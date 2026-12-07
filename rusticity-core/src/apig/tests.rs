use super::*;
use aws_smithy_http_client::test_util::infallible_client_fn;

fn client() -> ApiGatewayClient {
    let http = infallible_client_fn(|request| {
        let body = match request.uri().path() {
            // API Gateway v1 names its collections `item`.
            "/restapis" => serde_json::json!({"item": [
                {"id": "a1", "name": "orders", "apiStatus": "UPDATING",
                 "endpointConfiguration": {"types": ["REGIONAL"]},
                 "securityPolicy": "TLS_1_2"},
                {"id": "a2", "name": "legacy"},
            ]}),
            "/v2/apis" => serde_json::json!({"items": [
                {"apiId": "h1", "name": "web", "protocolType": "HTTP",
                 "routeSelectionExpression": "$request.method $request.path"},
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
