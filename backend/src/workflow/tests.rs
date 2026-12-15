use super::*;
use async_trait::async_trait;
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Arc;

fn registry() -> Registry {
    let service_id = ServiceId("test".to_owned());
    let mut name = BTreeMap::new();
    name.insert("en".to_owned(), "Test".to_owned());
    let mut description = BTreeMap::new();
    description.insert("en".to_owned(), "Test connector".to_owned());
    let mut label = BTreeMap::new();
    label.insert("en".to_owned(), "Value".to_owned());

    let action = ActionDescriptor {
        id: ActionId("test.received".to_owned()),
        service: service_id.clone(),
        version: 1,
        description: I18n(description.clone()),
        hook: HookKind::Poll {
            default_interval_s: 60,
        },
        params: Vec::new(),
        outputs: vec![OutputSpec {
            key: "message_id".to_owned(),
            ty: ValueType::String,
            always: true,
            label: I18n(label.clone()),
        }],
    };
    let reaction = ReactionDescriptor {
        id: ReactionId("test.echo".to_owned()),
        service: service_id.clone(),
        version: 1,
        description: I18n(description),
        params: vec![ParamSpec {
            key: "value".to_owned(),
            ty: ValueType::String,
            required: true,
            templatable: true,
            label: I18n(label),
            options: None,
        }],
        outputs: vec![OutputSpec {
            key: "value".to_owned(),
            ty: ValueType::String,
            always: true,
            label: I18n(BTreeMap::new()),
        }],
    };
    let action_implementation_descriptor = action.clone();
    let reaction_implementation_descriptor = reaction.clone();
    let descriptor = ServiceDescriptor {
        id: service_id,
        name: I18n(name),
        auth: AuthKind::None,
        actions: vec![action],
        reactions: vec![reaction],
    };

    let mut registry = Registry::default();
    registry.register_service(descriptor).unwrap();
    registry
        .register_action(ActionImpl::Poll(Arc::new(TestPollingAction {
            descriptor: action_implementation_descriptor,
        })))
        .unwrap();
    registry
        .register_reaction(Arc::new(TestReaction {
            descriptor: reaction_implementation_descriptor,
        }))
        .unwrap();
    registry
}

#[test]
fn oauth_auth_kind_uses_the_documented_catalogue_name() {
    let auth = AuthKind::OAuth2 {
        provider: "google".to_owned(),
        scopes: vec!["gmail.readonly".to_owned()],
    };

    assert_eq!(
        serde_json::to_value(auth).unwrap(),
        json!({
            "kind": "oauth2",
            "provider": "google",
            "scopes": ["gmail.readonly"]
        }),
    );
}

struct TestPollingAction {
    descriptor: ActionDescriptor,
}

#[async_trait]
impl PollingAction for TestPollingAction {
    fn descriptor(&self) -> &ActionDescriptor {
        &self.descriptor
    }

    async fn init_cursor(
        &self,
        _ctx: &ExecCtx<'_>,
        _params: &ResolvedParams,
    ) -> Result<serde_json::Value, ConnectorError> {
        Ok(serde_json::Value::Null)
    }

    async fn poll(
        &self,
        _ctx: &ExecCtx<'_>,
        _params: &ResolvedParams,
        cursor: &serde_json::Value,
    ) -> Result<PollResult, ConnectorError> {
        Ok(PollResult {
            events: Vec::new(),
            next: cursor.clone(),
        })
    }
}

struct TestReaction {
    descriptor: ReactionDescriptor,
}

#[async_trait]
impl Reaction for TestReaction {
    fn descriptor(&self) -> &ReactionDescriptor {
        &self.descriptor
    }

    async fn execute(
        &self,
        _ctx: &ExecCtx<'_>,
        params: ResolvedParams,
    ) -> Result<Outputs, ConnectorError> {
        Ok(params)
    }
}

fn compile_value(value: serde_json::Value) -> Result<CompiledWorkflow, Vec<ValidationError>> {
    let definition = serde_json::from_value::<WorkflowDefinition>(value).unwrap();
    compile(
        &definition,
        0,
        &registry(),
        &[],
        ValidationLimits::default(),
    )
}

#[test]
fn compiles_a_whole_value_reference_with_its_type() {
    let compiled = compile_value(json!({
        "schema_version": 1,
        "trigger": { "action": "test.received" },
        "body": {
            "steps": [{
                "id": "node_1",
                "reaction": "test.echo",
                "params": { "value": "{{ trigger.message_id }}" }
            }]
        }
    }))
    .unwrap();

    assert!(matches!(
        compiled.body.steps[0].params.get("value"),
        Some(ParamInput::WholeRef(KeyPath { node: NodeId(node), key }))
            if node == "trigger" && key == "message_id"
    ));
}

#[test]
fn rejects_references_to_the_other_condition_branch() {
    let errors = compile_value(json!({
        "schema_version": 1,
        "trigger": { "action": "test.received" },
        "body": {
            "branch": {
                "id": "node_1",
                "predicate": { "all": [{
                    "left": { "ref": "trigger.message_id" },
                    "op": "equals",
                    "right": { "literal": "match" }
                }] },
                "then": {
                    "steps": [{
                        "id": "node_2",
                        "reaction": "test.echo",
                        "params": { "value": "{{ node_4.value }}" }
                    }]
                },
                "else": {
                    "steps": [{
                        "id": "node_4",
                        "reaction": "test.echo",
                        "params": { "value": "other" }
                    }]
                }
            }
        }
    }))
    .unwrap_err();

    assert!(errors.iter().any(|error| {
        error.code == ErrorCode::UnreachableReference
            && error.path == "/body/branch/then/steps/0/params/value"
    }));
}

#[test]
fn rejects_a_condition_with_two_ineffective_branches() {
    let errors = compile_value(json!({
        "schema_version": 1,
        "trigger": { "action": "test.received" },
        "body": {
            "branch": {
                "id": "node_1",
                "predicate": { "all": [{
                    "left": { "ref": "trigger.message_id" },
                    "op": "is_empty"
                }] },
                "then": {},
                "else": {}
            }
        }
    }))
    .unwrap_err();

    assert!(errors
        .iter()
        .any(|error| error.code == ErrorCode::EmptyCondition));
    assert!(errors
        .iter()
        .any(|error| error.code == ErrorCode::NoReaction));
    assert!(!errors
        .iter()
        .any(|error| error.code == ErrorCode::InvalidPredicate));
}

#[test]
fn template_parser_rejects_malformed_references() {
    let parsed = parse_template("file: {{ trigger.message_id }}").unwrap();
    assert_eq!(parsed.0.len(), 2);
    assert!(parse_template("{{ trigger }}").is_err());
    assert!(parse_template("{{ trigger.message_id").is_err());
}

#[test]
fn definition_rejects_unknown_fields() {
    let result = serde_json::from_value::<WorkflowDefinition>(json!({
        "schema_version": 1,
        "unexpected": true,
        "trigger": { "action": "test.received" },
        "body": { "steps": [{
            "id": "node_1",
            "reaction": "test.echo",
            "params": { "value": "ok" }
        }] }
    }));

    assert!(result.is_err());
}
