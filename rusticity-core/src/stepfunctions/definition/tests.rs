use super::*;
use crate::config::AwsConfig;

const DEFINITION: &str = r#"{"StartAt":"Zed","Comment":"order flow","States":{
  "Zed":{"Type":"Task","Resource":"arn:aws:lambda:us-east-1:123456789012:function:charge","Next":"Route"},
  "Route":{"Type":"Choice","Choices":[{"Variable":"$.ok","BooleanEquals":true,"Next":"Fan out"},
      {"Variable":"$.no","BooleanEquals":true,"Next":"Fan out"}],"Default":"Failed"},
  "Fan out":{"Type":"Parallel","Next":"Done","Branches":[{"StartAt":"Notify","States":{
      "Notify":{"Type":"Task","Resource":"arn:aws:states:::sns:publish","End":true}}}]},
  "Done":{"Type":"Succeed"},
  "Failed":{"Type":"Fail"}}}"#;

#[test]
fn the_definition_keeps_the_order_it_was_written_in() {
    let text = pretty(DEFINITION);
    let at = |needle: &str| text.find(needle).unwrap_or_else(|| panic!("no {needle}"));
    assert!(at("\"StartAt\"") < at("\"Comment\"") && at("\"Comment\"") < at("\"States\""));
    assert!(at("\"Zed\"") < at("\"Route\"") && at("\"Route\"") < at("\"Fan out\""));
    assert!(text.contains("\n    \"Zed\": {\n      \"Type\": \"Task\","));
}

#[test]
fn pretty_json_is_json_again_and_text_that_is_not_json_stays() {
    let a: serde_json::Value = serde_json::from_str(DEFINITION).unwrap();
    let b: serde_json::Value = serde_json::from_str(&pretty(DEFINITION)).unwrap();
    assert_eq!(a, b);
    assert_eq!(pretty("not json"), "not json");
    assert_eq!(
        pretty(r#"{"a":[],"b":{},"c":"q\"x"}"#),
        "{\n  \"a\": [],\n  \"b\": {},\n  \"c\": \"q\\\"x\"\n}"
    );
}

#[test]
fn the_states_table_lists_each_state_in_order_with_its_resource_and_next() {
    let rows = states(DEFINITION);
    let got: Vec<_> = rows
        .iter()
        .map(|r| {
            (
                r.name.as_str(),
                r.kind.as_str(),
                r.resource.as_str(),
                r.next.as_str(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (
                "Zed",
                "Task",
                "arn:aws:lambda:us-east-1:123456789012:function:charge",
                "Route"
            ),
            ("Route", "Choice", "", "Fan out, Default Failed"),
            ("Fan out", "Parallel", "", "Done"),
            (
                "Fan out / Notify",
                "Task",
                "arn:aws:states:::sns:publish",
                "End"
            ),
            ("Done", "Succeed", "", "End"),
            ("Failed", "Fail", "", "End"),
        ]
    );
}

#[test]
fn text_that_is_no_definition_has_no_states() {
    assert!(states("nope").is_empty());
    assert!(states("{}").is_empty());
}

fn config() -> AwsConfig {
    let sdk = aws_config::SdkConfig::builder()
        .behavior_version(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1"))
        .build();
    AwsConfig::from_sdk_config(sdk, "us-east-1", "123456789012")
}

const CALLS: &str = r#"{"StartAt":"A","States":{
  "A":{"Type":"Task","Resource":"arn:aws:lambda:us-east-1:123456789012:function:direct","Next":"B"},
  "B":{"Type":"Task","Resource":"arn:aws:states:::lambda:invoke","Parameters":{"FunctionName":"invoked:live","Payload.$":"$"},"Next":"C"},
  "C":{"Type":"Task","Resource":"arn:aws:states:::lambda:invoke.waitForTaskToken","Parameters":{"FunctionName":"arn:aws:lambda:us-east-1:123456789012:function:full:1"},"Next":"D"},
  "D":{"Type":"Task","Resource":"arn:aws:states:::sns:publish","Parameters":{"TopicArn":"arn:aws:sns:us-east-1:123456789012:alerts"},"Next":"E"},
  "E":{"Type":"Task","Resource":"arn:aws:states:::sqs:sendMessage","Parameters":{"QueueUrl":"https://sqs.us-east-1.amazonaws.com/123456789012/jobs"},"Next":"F"},
  "F":{"Type":"Task","Resource":"arn:aws:states:::dynamodb:putItem","Parameters":{"TableName":"orders"},"Next":"G"},
  "G":{"Type":"Task","Resource":"arn:aws:states:::ecs:runTask.sync","Parameters":{"Cluster":"arn:aws:ecs:us-east-1:123456789012:cluster/batch"},"Next":"H"},
  "H":{"Type":"Task","Resource":"arn:aws:states:::glue:startJobRun.sync","Parameters":{"JobName":"etl"},"Next":"I"},
  "I":{"Type":"Task","Resource":"arn:aws:states:::states:startExecution.sync:2","Parameters":{"StateMachineArn":"arn:aws:states:us-east-1:123456789012:stateMachine:child"},"Next":"J"},
  "J":{"Type":"Task","Resource":"arn:aws:states:::events:putEvents","Parameters":{"Entries":[{"EventBusName":"bus","Detail":"{}"}]},"Next":"K"},
  "K":{"Type":"Task","Resource":"arn:aws:states:::aws-sdk:s3:putObject","Parameters":{"Bucket":"archive","Key":"k"},"Next":"L"},
  "L":{"Type":"Map","ItemReader":{"Resource":"arn:aws:states:::s3:getObject","Parameters":{"Bucket":"inputs","Key":"x"}},
       "ItemProcessor":{"StartAt":"M","States":{"M":{"Type":"Task","Resource":"arn:aws:states:::lambda:invoke","Arguments":{"FunctionName":"in-map"},"End":true}}},"End":true},
  "N":{"Type":"Task","Resource":"arn:aws:states:::lambda:invoke","Parameters":{"FunctionName.$":"$.fn"},"End":true},
  "O":{"Type":"Task","Resource":"arn:aws:states:::lambda:invoke","Parameters":{"FunctionName":"direct"},"End":true}}}"#;

#[test]
fn a_definition_names_what_its_tasks_call() {
    let p = "arn:aws";
    assert_eq!(
        call_targets(&config(), CALLS),
        [
            format!("{p}:lambda:us-east-1:123456789012:function:direct"),
            format!("{p}:lambda:us-east-1:123456789012:function:invoked"),
            format!("{p}:lambda:us-east-1:123456789012:function:full:1"),
            format!("{p}:sns:us-east-1:123456789012:alerts"),
            format!("{p}:sqs:us-east-1:123456789012:jobs"),
            format!("{p}:dynamodb:us-east-1:123456789012:table/orders"),
            format!("{p}:ecs:us-east-1:123456789012:cluster/batch"),
            format!("{p}:glue:us-east-1:123456789012:job/etl"),
            format!("{p}:states:us-east-1:123456789012:stateMachine:child"),
            format!("{p}:events:us-east-1:123456789012:event-bus/bus"),
            format!("{p}:s3:::archive"),
            format!("{p}:s3:::inputs"),
            format!("{p}:lambda:us-east-1:123456789012:function:in-map"),
        ]
    );
}

#[test]
fn a_computed_parameter_or_text_that_is_no_definition_names_nothing() {
    assert!(call_targets(&config(), "nope").is_empty());
    let dynamic = r#"{"States":{"A":{"Type":"Task","Resource":"arn:aws:states:::sqs:sendMessage","Parameters":{"QueueUrl.$":"$.q","MessageBody":"{% $x %}"}}}}"#;
    assert!(call_targets(&config(), dynamic).is_empty());
}
