use super::catalogue::{
    ConnectorError, Credentials, ExecCtx, Outputs, ParamSpec, Registry, ResolvedParams, Value,
};
use super::definition::{KeyPath, NodeId, Operator};
use super::template::{Segment, Template};
use super::validation::{
    CompiledClause, CompiledOperand, CompiledPredicate, CompiledReaction, CompiledSequence,
    CompiledWorkflow, ParamInput,
};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StepStatus {
    Succeeded,
    Failed,
    Skipped,
}

#[derive(Clone, Debug)]
pub struct ExecutionStep {
    pub node_id: NodeId,
    pub sequence: u32,
    pub status: StepStatus,
    pub attempt: u32,
    pub input: Option<ResolvedParams>,
    pub output: Option<Outputs>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ExecutionOutcome {
    pub succeeded: bool,
    pub steps: Vec<ExecutionStep>,
    pub context: RunContext,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StepError {
    MissingValue(KeyPath),
    Connector(String),
    MissingConnector(String),
}

impl fmt::Display for StepError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingValue(path) => {
                write!(
                    formatter,
                    "required value '{}.{}' is missing",
                    path.node.0, path.key
                )
            }
            Self::Connector(message) => formatter.write_str(message),
            Self::MissingConnector(id) => write!(formatter, "reaction '{id}' is not executable"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct RunContext {
    values: BTreeMap<NodeId, Outputs>,
}

impl RunContext {
    pub fn from_trigger(payload: Outputs) -> Self {
        Self {
            values: BTreeMap::from([(NodeId("trigger".to_owned()), payload)]),
        }
    }

    pub fn values(&self) -> &BTreeMap<NodeId, Outputs> {
        &self.values
    }

    pub fn resolve(
        &self,
        input: &ParamInput,
        spec: &ParamSpec,
        output_specs: &BTreeMap<NodeId, BTreeMap<String, super::OutputSpec>>,
    ) -> Result<Option<Value>, StepError> {
        match input {
            ParamInput::Literal(value) => Ok(Some(value.clone())),
            ParamInput::WholeRef(path) => {
                let value = self.lookup(path);
                if let Some(value) = value.filter(|value| *value != &Value::Null) {
                    return Ok(Some(value.clone()));
                }
                let always = output_specs
                    .get(&path.node)
                    .and_then(|outputs| outputs.get(&path.key))
                    .is_some_and(|output| output.always);
                if always || spec.required {
                    Err(StepError::MissingValue(path.clone()))
                } else {
                    Ok(None)
                }
            }
            ParamInput::Template(template) => {
                let text = self.render_template(template, output_specs)?;
                Ok(Some(Value::String(text)))
            }
        }
    }

    fn lookup(&self, path: &KeyPath) -> Option<&Value> {
        self.values.get(&path.node)?.get(&path.key)
    }

    fn render_template(
        &self,
        template: &Template,
        output_specs: &BTreeMap<NodeId, BTreeMap<String, super::OutputSpec>>,
    ) -> Result<String, StepError> {
        let mut rendered = String::new();
        for segment in &template.0 {
            match segment {
                Segment::Text(text) => rendered.push_str(text),
                Segment::Ref(path) => {
                    match self.lookup(path).filter(|value| *value != &Value::Null) {
                        Some(value) => rendered.push_str(&value.to_text()),
                        None => {
                            let always = output_specs
                                .get(&path.node)
                                .and_then(|outputs| outputs.get(&path.key))
                                .is_some_and(|output| output.always);
                            if always {
                                return Err(StepError::MissingValue(path.clone()));
                            }
                        }
                    }
                }
            }
        }
        Ok(rendered)
    }

    fn insert(&mut self, node: NodeId, outputs: Outputs) {
        self.values.insert(node, outputs);
    }
}

impl Value {
    fn to_text(&self) -> String {
        match self {
            Self::Null => String::new(),
            Self::Bool(value) => value.to_string(),
            Self::Number(value) => value.to_string(),
            Self::String(value) => value.clone(),
            Self::DateTime(value) => value.to_rfc3339(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ExecutorConfig {
    pub max_attempts: u32,
    pub call_timeout: Duration,
    pub base_retry_delay: Duration,
    pub max_retry_delay: Duration,
}

impl Default for ExecutorConfig {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            call_timeout: Duration::from_secs(15),
            base_retry_delay: Duration::from_millis(250),
            max_retry_delay: Duration::from_secs(30),
        }
    }
}

pub struct Executor {
    registry: Arc<Registry>,
    http: reqwest::Client,
    config: ExecutorConfig,
}

impl Executor {
    pub fn new(
        registry: Arc<Registry>,
        mut config: ExecutorConfig,
    ) -> Result<Self, reqwest::Error> {
        config.max_attempts = config.max_attempts.max(1);
        let http = reqwest::Client::builder()
            .timeout(config.call_timeout)
            .build()?;
        Ok(Self {
            registry,
            http,
            config,
        })
    }

    pub async fn execute(
        &self,
        workflow: &CompiledWorkflow,
        trigger_payload: Outputs,
        run_id: Uuid,
        credentials: &HashMap<Uuid, Credentials>,
    ) -> ExecutionOutcome {
        let mut state = ExecutionState {
            context: RunContext::from_trigger(trigger_payload),
            steps: Vec::new(),
            next_sequence: 1,
        };
        let succeeded = self
            .execute_sequence(&workflow.body, workflow, run_id, credentials, &mut state)
            .await;
        ExecutionOutcome {
            succeeded,
            steps: state.steps,
            context: state.context,
        }
    }

    fn execute_sequence<'a>(
        &'a self,
        sequence: &'a CompiledSequence,
        workflow: &'a CompiledWorkflow,
        run_id: Uuid,
        credentials: &'a HashMap<Uuid, Credentials>,
        state: &'a mut ExecutionState,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = bool> + Send + 'a>> {
        Box::pin(async move {
            for (index, reaction) in sequence.steps.iter().enumerate() {
                match self
                    .execute_reaction(reaction, workflow, run_id, credentials, state)
                    .await
                {
                    Ok(()) => {}
                    Err(error) => {
                        self.skip_remaining(sequence, index + 1, state);
                        if let Some(condition) = sequence.branch.as_deref() {
                            self.push_skipped(condition.id.clone(), state);
                        }
                        let _ = error;
                        return false;
                    }
                }
            }

            let Some(condition) = sequence.branch.as_deref() else {
                return true;
            };
            let result = evaluate_predicate(&condition.predicate, &state.context);
            let branch = if result { "then" } else { "else" };
            let mut outputs = Outputs::new();
            outputs.insert("result".to_owned(), Value::Bool(result));
            outputs.insert("branch".to_owned(), Value::String(branch.to_owned()));
            state.context.insert(condition.id.clone(), outputs.clone());
            state.steps.push(ExecutionStep {
                node_id: condition.id.clone(),
                sequence: state.next_sequence,
                status: StepStatus::Succeeded,
                attempt: 1,
                input: None,
                output: Some(outputs),
                error: None,
            });
            state.next_sequence += 1;

            let taken = if result {
                &condition.then
            } else {
                &condition.otherwise
            };
            self.execute_sequence(taken, workflow, run_id, credentials, state)
                .await
        })
    }

    async fn execute_reaction(
        &self,
        reaction: &CompiledReaction,
        workflow: &CompiledWorkflow,
        run_id: Uuid,
        credentials: &HashMap<Uuid, Credentials>,
        state: &mut ExecutionState,
    ) -> Result<(), StepError> {
        let Some(connector) = self.registry.reaction_impl(&reaction.reaction).cloned() else {
            let error = StepError::MissingConnector(reaction.reaction.0.clone());
            self.push_failure(reaction, None, 0, error.to_string(), state);
            return Err(error);
        };
        let descriptor = connector.descriptor();
        let mut params = ResolvedParams::new();
        for (key, input) in &reaction.params {
            let Some(spec) = descriptor.params.iter().find(|spec| &spec.key == key) else {
                continue;
            };
            match state.context.resolve(input, spec, &workflow.output_specs) {
                Ok(Some(value)) => {
                    params.insert(key.clone(), value);
                }
                Ok(None) => {}
                Err(error) => {
                    self.push_failure(reaction, Some(params), 0, error.to_string(), state);
                    return Err(error);
                }
            }
        }

        let trigger_payload = state
            .context
            .values
            .get(&NodeId("trigger".to_owned()))
            .cloned();
        let mut attempt = 0;
        loop {
            attempt += 1;
            let context = ExecCtx {
                credentials: reaction
                    .connection_id
                    .and_then(|connection_id| credentials.get(&connection_id)),
                trigger_payload: trigger_payload.as_ref(),
                http: &self.http,
                idempotency_key: Some(format!("{run_id}:{}", reaction.id.0)),
            };
            let result = tokio::time::timeout(
                self.config.call_timeout,
                connector.execute(&context, params.clone()),
            )
            .await
            .unwrap_or_else(|_| {
                Err(ConnectorError::Transient {
                    message: "connector call timed out".to_owned(),
                    retry_after: None,
                })
            });

            match result {
                Ok(outputs) => {
                    if let Some(output) = descriptor.outputs.iter().find(|output| {
                        output.always
                            && outputs
                                .get(&output.key)
                                .is_none_or(|value| *value == Value::Null)
                    }) {
                        let error = StepError::MissingValue(KeyPath {
                            node: reaction.id.clone(),
                            key: output.key.clone(),
                        });
                        self.push_failure(
                            reaction,
                            Some(params),
                            attempt,
                            error.to_string(),
                            state,
                        );
                        return Err(error);
                    }
                    state.context.insert(reaction.id.clone(), outputs.clone());
                    state.steps.push(ExecutionStep {
                        node_id: reaction.id.clone(),
                        sequence: state.next_sequence,
                        status: StepStatus::Succeeded,
                        attempt,
                        input: Some(params),
                        output: Some(outputs),
                        error: None,
                    });
                    state.next_sequence += 1;
                    return Ok(());
                }
                Err(ConnectorError::Transient {
                    message,
                    retry_after,
                }) if attempt < self.config.max_attempts => {
                    let delay = retry_after.unwrap_or_else(|| self.retry_delay(run_id, attempt));
                    tokio::time::sleep(delay.min(self.config.max_retry_delay)).await;
                    let _ = message;
                }
                Err(error) => {
                    let error = StepError::Connector(error.to_string());
                    self.push_failure(reaction, Some(params), attempt, error.to_string(), state);
                    return Err(error);
                }
            }
        }
    }

    fn retry_delay(&self, run_id: Uuid, attempt: u32) -> Duration {
        let factor = 2_u32.saturating_pow(attempt.saturating_sub(1)).min(32);
        let base = self.config.base_retry_delay.saturating_mul(factor);
        let jitter_byte = run_id.as_bytes()[attempt as usize % 16];
        let jitter_percent = 80 + (jitter_byte % 41) as u32;
        base.mul_f64(f64::from(jitter_percent) / 100.0)
            .min(self.config.max_retry_delay)
    }

    fn push_failure(
        &self,
        reaction: &CompiledReaction,
        input: Option<ResolvedParams>,
        attempt: u32,
        error: String,
        state: &mut ExecutionState,
    ) {
        state.steps.push(ExecutionStep {
            node_id: reaction.id.clone(),
            sequence: state.next_sequence,
            status: StepStatus::Failed,
            attempt,
            input,
            output: None,
            error: Some(error),
        });
        state.next_sequence += 1;
    }

    fn skip_remaining(
        &self,
        sequence: &CompiledSequence,
        start: usize,
        state: &mut ExecutionState,
    ) {
        for reaction in sequence.steps.iter().skip(start) {
            self.push_skipped(reaction.id.clone(), state);
        }
    }

    fn push_skipped(&self, node_id: NodeId, state: &mut ExecutionState) {
        state.steps.push(ExecutionStep {
            node_id,
            sequence: state.next_sequence,
            status: StepStatus::Skipped,
            attempt: 0,
            input: None,
            output: None,
            error: None,
        });
        state.next_sequence += 1;
    }
}

struct ExecutionState {
    context: RunContext,
    steps: Vec<ExecutionStep>,
    next_sequence: u32,
}

fn evaluate_predicate(predicate: &CompiledPredicate, context: &RunContext) -> bool {
    match predicate {
        CompiledPredicate::All(clauses) => clauses
            .iter()
            .all(|clause| evaluate_clause(clause, context)),
        CompiledPredicate::Any(clauses) => clauses
            .iter()
            .any(|clause| evaluate_clause(clause, context)),
    }
}

fn evaluate_clause(clause: &CompiledClause, context: &RunContext) -> bool {
    let left = evaluate_operand(&clause.left, context);
    let right = clause
        .right
        .as_ref()
        .map(|operand| evaluate_operand(operand, context));
    let right = right.as_ref();

    match clause.op {
        Operator::IsEmpty => is_empty(&left),
        Operator::IsNotEmpty => !is_empty(&left),
        Operator::Equals => right.is_some_and(|right| positive_equals(&left, right)),
        Operator::NotEquals => right.is_some_and(|right| !positive_equals(&left, right)),
        Operator::Contains => {
            right.is_some_and(|right| string_pair(&left, right, |a, b| a.contains(b)))
        }
        Operator::NotContains => {
            right.is_some_and(|right| !string_pair(&left, right, |a, b| a.contains(b)))
        }
        Operator::StartsWith => {
            right.is_some_and(|right| string_pair(&left, right, |a, b| a.starts_with(b)))
        }
        Operator::EndsWith => {
            right.is_some_and(|right| string_pair(&left, right, |a, b| a.ends_with(b)))
        }
        Operator::Gt => {
            right.is_some_and(|right| compare_values(&left, right, |ordering| ordering.is_gt()))
        }
        Operator::Gte => {
            right.is_some_and(|right| compare_values(&left, right, |ordering| !ordering.is_lt()))
        }
        Operator::Lt => {
            right.is_some_and(|right| compare_values(&left, right, |ordering| ordering.is_lt()))
        }
        Operator::Lte => {
            right.is_some_and(|right| compare_values(&left, right, |ordering| !ordering.is_gt()))
        }
    }
}

fn evaluate_operand(operand: &CompiledOperand, context: &RunContext) -> Value {
    match operand {
        CompiledOperand::Ref(path) => context.lookup(path).cloned().unwrap_or(Value::Null),
        CompiledOperand::Literal(value) => value.clone(),
    }
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(value) => value.is_empty(),
        _ => false,
    }
}

fn positive_equals(left: &Value, right: &Value) -> bool {
    !matches!(left, Value::Null) && !matches!(right, Value::Null) && left == right
}

fn string_pair(left: &Value, right: &Value, operation: impl FnOnce(&str, &str) -> bool) -> bool {
    match (left, right) {
        (Value::String(left), Value::String(right)) => {
            operation(&left.to_lowercase(), &right.to_lowercase())
        }
        _ => false,
    }
}

fn compare_values(
    left: &Value,
    right: &Value,
    operation: impl FnOnce(std::cmp::Ordering) -> bool,
) -> bool {
    let ordering = match (left, right) {
        (Value::Number(left), Value::Number(right)) => left.partial_cmp(right),
        (Value::DateTime(left), Value::DateTime(right)) => Some(left.cmp(right)),
        _ => None,
    };
    ordering.is_some_and(operation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::{
        ActionId, AuthKind, CompiledCondition, I18n, OutputSpec, Reaction, ReactionDescriptor,
        ServiceDescriptor, ServiceId, ValueType,
    };
    use async_trait::async_trait;
    use std::sync::Mutex;

    fn param_spec(required: bool) -> ParamSpec {
        ParamSpec {
            key: "value".to_owned(),
            ty: ValueType::String,
            required,
            templatable: true,
            label: I18n(BTreeMap::new()),
            options: None,
        }
    }

    fn output_spec(always: bool) -> super::super::OutputSpec {
        OutputSpec {
            key: "optional".to_owned(),
            ty: ValueType::String,
            always,
            label: I18n(BTreeMap::new()),
        }
    }

    #[test]
    fn optional_missing_whole_value_is_omitted() {
        let context = RunContext::from_trigger(Outputs::new());
        let path = KeyPath {
            node: NodeId("trigger".to_owned()),
            key: "optional".to_owned(),
        };
        let inputs = BTreeMap::from([(
            path.node.clone(),
            BTreeMap::from([(path.key.clone(), output_spec(false))]),
        )]);

        assert_eq!(
            context
                .resolve(&ParamInput::WholeRef(path), &param_spec(false), &inputs)
                .unwrap(),
            None
        );
    }

    #[test]
    fn required_missing_whole_value_fails() {
        let context = RunContext::from_trigger(Outputs::new());
        let path = KeyPath {
            node: NodeId("trigger".to_owned()),
            key: "optional".to_owned(),
        };
        let inputs = BTreeMap::from([(
            path.node.clone(),
            BTreeMap::from([(path.key.clone(), output_spec(false))]),
        )]);

        assert_eq!(
            context.resolve(&ParamInput::WholeRef(path), &param_spec(true), &inputs),
            Err(StepError::MissingValue(KeyPath {
                node: NodeId("trigger".to_owned()),
                key: "optional".to_owned(),
            }))
        );
    }

    #[test]
    fn missing_optional_template_reference_renders_empty_text() {
        let context = RunContext::from_trigger(Outputs::new());
        let path = KeyPath {
            node: NodeId("trigger".to_owned()),
            key: "optional".to_owned(),
        };
        let template = Template(vec![
            Segment::Text("prefix:".to_owned()),
            Segment::Ref(path.clone()),
        ]);
        let inputs = BTreeMap::from([(
            path.node.clone(),
            BTreeMap::from([(path.key.clone(), output_spec(false))]),
        )]);

        assert_eq!(
            context
                .resolve(&ParamInput::Template(template), &param_spec(true), &inputs)
                .unwrap(),
            Some(Value::String("prefix:".to_owned()))
        );
    }

    #[test]
    fn negated_predicate_operator_is_true_for_missing_operand() {
        let clause = CompiledClause {
            left: CompiledOperand::Literal(Value::Null),
            op: Operator::NotEquals,
            right: Some(CompiledOperand::Literal(Value::String("x".to_owned()))),
        };

        assert!(evaluate_clause(
            &clause,
            &RunContext::from_trigger(Outputs::new())
        ));
    }

    #[derive(Debug)]
    struct EchoReaction {
        descriptor: ReactionDescriptor,
        observed_key: Mutex<Option<String>>,
        observed_trigger: Mutex<Option<Outputs>>,
    }

    #[async_trait]
    impl Reaction for EchoReaction {
        fn descriptor(&self) -> &ReactionDescriptor {
            &self.descriptor
        }

        async fn execute(
            &self,
            context: &ExecCtx<'_>,
            params: ResolvedParams,
        ) -> Result<Outputs, ConnectorError> {
            *self.observed_key.lock().unwrap() = context.idempotency_key.clone();
            *self.observed_trigger.lock().unwrap() = context.trigger_payload.cloned();
            Ok(params)
        }
    }

    #[tokio::test]
    async fn executor_records_only_the_taken_branch_and_sets_idempotency_key() {
        let service_id = ServiceId("test".to_owned());
        let reaction_id = super::super::ReactionId("test.echo".to_owned());
        let descriptor = ReactionDescriptor {
            id: reaction_id.clone(),
            service: service_id.clone(),
            version: 1,
            description: I18n(BTreeMap::new()),
            params: vec![param_spec(true)],
            outputs: vec![OutputSpec {
                key: "value".to_owned(),
                ty: ValueType::String,
                always: true,
                label: I18n(BTreeMap::new()),
            }],
        };
        let reaction = Arc::new(EchoReaction {
            descriptor: descriptor.clone(),
            observed_key: Mutex::new(None),
            observed_trigger: Mutex::new(None),
        });
        let mut registry = Registry::default();
        registry
            .register_service(ServiceDescriptor {
                id: service_id,
                name: I18n(BTreeMap::new()),
                auth: AuthKind::None,
                actions: Vec::new(),
                reactions: vec![descriptor],
            })
            .unwrap();
        registry.register_reaction(reaction.clone()).unwrap();

        let then_reaction = CompiledReaction {
            id: NodeId("node_2".to_owned()),
            reaction: reaction_id,
            connection_id: None,
            params: BTreeMap::from([(
                "value".to_owned(),
                ParamInput::Literal(Value::String("taken".to_owned())),
            )]),
        };
        let workflow = CompiledWorkflow {
            trigger: super::super::CompiledTrigger {
                action: ActionId("test.received".to_owned()),
                connection_id: None,
                params: BTreeMap::new(),
            },
            body: CompiledSequence {
                steps: Vec::new(),
                branch: Some(Box::new(CompiledCondition {
                    id: NodeId("node_1".to_owned()),
                    predicate: CompiledPredicate::All(vec![CompiledClause {
                        left: CompiledOperand::Literal(Value::Bool(true)),
                        op: Operator::Equals,
                        right: Some(CompiledOperand::Literal(Value::Bool(true))),
                    }]),
                    then: CompiledSequence {
                        steps: vec![then_reaction],
                        branch: None,
                    },
                    otherwise: CompiledSequence {
                        steps: vec![CompiledReaction {
                            id: NodeId("node_3".to_owned()),
                            reaction: super::super::ReactionId("test.echo".to_owned()),
                            connection_id: None,
                            params: BTreeMap::from([(
                                "value".to_owned(),
                                ParamInput::Literal(Value::String("not-taken".to_owned())),
                            )]),
                        }],
                        branch: None,
                    },
                })),
            },
            output_specs: BTreeMap::new(),
        };
        let run_id = Uuid::new_v4();
        let executor = Executor::new(Arc::new(registry), ExecutorConfig::default()).unwrap();
        let trigger_payload = Outputs::from([(
            "subject".to_owned(),
            Value::String("original subject".to_owned()),
        )]);
        let outcome = executor
            .execute(&workflow, trigger_payload.clone(), run_id, &HashMap::new())
            .await;

        assert!(outcome.succeeded);
        assert_eq!(outcome.steps.len(), 2);
        assert_eq!(outcome.steps[0].node_id.0, "node_1");
        assert_eq!(outcome.steps[1].node_id.0, "node_2");
        assert_eq!(
            *reaction.observed_key.lock().unwrap(),
            Some(format!("{run_id}:node_2"))
        );
        assert_eq!(
            *reaction.observed_trigger.lock().unwrap(),
            Some(trigger_payload)
        );
    }
}
