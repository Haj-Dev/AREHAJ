use super::catalogue::{
    AuthKind, CatalogueView, OutputSpec, ParamSpec, ServiceId, Value, ValueType,
};
use super::definition::{
    ActionId, Clause, KeyPath, NodeId, Operand, Operator, Predicate, ReactionId, ReactionNode,
    Sequence, WorkflowDefinition,
};
use super::template::{parse_template, Segment, Template};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidShape,
    UnsupportedSchemaVersion,
    NoReaction,
    EmptyCondition,
    InvalidNodeId,
    DuplicateNodeId,
    TooManyNodes,
    TooDeep,
    UnknownAction,
    UnknownReaction,
    MissingParam,
    UnknownParam,
    InvalidParam,
    NotTemplatable,
    InvalidTemplate,
    UnknownNode,
    UnreachableReference,
    UnknownOutput,
    TypeMismatch,
    InvalidPredicate,
    InvalidConnection,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ValidationError {
    pub code: ErrorCode,
    pub path: String,
    pub message: String,
}

#[derive(Clone, Copy, Debug)]
pub struct ValidationLimits {
    pub max_nodes: usize,
    pub max_depth: usize,
}

impl Default for ValidationLimits {
    fn default() -> Self {
        Self {
            max_nodes: 50,
            max_depth: 8,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ConnectionSummary {
    pub id: Uuid,
    pub user_id: i32,
    pub service: ServiceId,
    pub scopes: Vec<String>,
    pub active: bool,
}

#[derive(Clone, Debug)]
pub struct CompiledWorkflow {
    pub trigger: CompiledTrigger,
    pub body: CompiledSequence,
    pub output_specs: BTreeMap<NodeId, BTreeMap<String, OutputSpec>>,
}

#[derive(Clone, Debug)]
pub struct CompiledTrigger {
    pub action: ActionId,
    pub connection_id: Option<Uuid>,
    pub params: BTreeMap<String, Value>,
}

#[derive(Clone, Debug)]
pub struct CompiledSequence {
    pub steps: Vec<CompiledReaction>,
    pub branch: Option<Box<CompiledCondition>>,
}

#[derive(Clone, Debug)]
pub struct CompiledReaction {
    pub id: NodeId,
    pub reaction: ReactionId,
    pub connection_id: Option<Uuid>,
    pub params: BTreeMap<String, ParamInput>,
}

#[derive(Clone, Debug)]
pub struct CompiledCondition {
    pub id: NodeId,
    pub predicate: CompiledPredicate,
    pub then: CompiledSequence,
    pub otherwise: CompiledSequence,
}

#[derive(Clone, Debug)]
pub enum CompiledPredicate {
    All(Vec<CompiledClause>),
    Any(Vec<CompiledClause>),
}

#[derive(Clone, Debug)]
pub struct CompiledClause {
    pub left: CompiledOperand,
    pub op: Operator,
    pub right: Option<CompiledOperand>,
}

#[derive(Clone, Debug)]
pub enum CompiledOperand {
    Ref(KeyPath),
    Literal(Value),
}

#[derive(Clone, Debug)]
pub enum ParamInput {
    Literal(Value),
    WholeRef(KeyPath),
    Template(Template),
}

#[derive(Clone, Debug)]
struct NodeInfo {
    outputs: BTreeMap<String, OutputSpec>,
}

struct Compiler<'a, C> {
    definition: &'a WorkflowDefinition,
    catalogue: &'a C,
    owner_id: i32,
    connections: &'a [ConnectionSummary],
    limits: ValidationLimits,
    errors: Vec<ValidationError>,
    nodes: BTreeMap<NodeId, NodeInfo>,
    node_count: usize,
}

pub fn compile<C: CatalogueView>(
    definition: &WorkflowDefinition,
    owner_id: i32,
    catalogue: &C,
    connections: &[ConnectionSummary],
    limits: ValidationLimits,
) -> Result<CompiledWorkflow, Vec<ValidationError>> {
    let mut compiler = Compiler {
        definition,
        catalogue,
        owner_id,
        connections,
        limits,
        errors: Vec::new(),
        nodes: BTreeMap::new(),
        node_count: 0,
    };

    if definition.schema_version != 1 {
        compiler.error(
            ErrorCode::UnsupportedSchemaVersion,
            "/schema_version",
            format!(
                "schema version {} is not supported",
                definition.schema_version
            ),
        );
    }

    compiler.collect_nodes();
    if !sequence_is_effective(&definition.body) {
        compiler.error(
            ErrorCode::NoReaction,
            "/body",
            "the workflow must contain at least one reaction",
        );
    }

    let trigger = compiler.compile_trigger();
    let visible = BTreeSet::from([NodeId("trigger".to_owned())]);
    let body = compiler.compile_sequence(&definition.body, visible, "/body");

    if compiler.errors.is_empty() {
        let output_specs = compiler
            .nodes
            .iter()
            .map(|(node_id, node)| (node_id.clone(), node.outputs.clone()))
            .collect();
        Ok(CompiledWorkflow {
            trigger,
            body,
            output_specs,
        })
    } else {
        Err(compiler.errors)
    }
}

impl<C: CatalogueView> Compiler<'_, C> {
    fn collect_nodes(&mut self) {
        self.node_count = 1;
        let trigger_id = NodeId("trigger".to_owned());
        let trigger_outputs = self
            .catalogue
            .action(&self.definition.trigger.action)
            .map(|descriptor| descriptor.outputs.clone())
            .unwrap_or_default();
        self.nodes
            .insert(trigger_id, make_node_info(trigger_outputs));

        self.collect_sequence(&self.definition.body, "/body", 0);
        if self.node_count > self.limits.max_nodes {
            self.error(
                ErrorCode::TooManyNodes,
                "/body",
                format!(
                    "workflow has {} nodes; the limit is {}",
                    self.node_count, self.limits.max_nodes
                ),
            );
        }
    }

    fn collect_sequence(&mut self, sequence: &Sequence, path: &str, condition_depth: usize) {
        for (index, reaction) in sequence.steps.iter().enumerate() {
            let reaction_path = format!("{path}/steps/{index}");
            self.node_count += 1;
            let outputs = self
                .catalogue
                .reaction(&reaction.reaction)
                .map(|descriptor| descriptor.outputs.clone())
                .unwrap_or_default();
            self.insert_node(reaction.id.clone(), outputs, &format!("{reaction_path}/id"));
        }

        let Some(condition) = sequence.branch.as_deref() else {
            return;
        };
        let branch_path = format!("{path}/branch");
        self.node_count += 1;
        self.insert_node(
            condition.id.clone(),
            vec![
                OutputSpec {
                    key: "result".to_owned(),
                    ty: ValueType::Boolean,
                    always: true,
                    label: super::catalogue::I18n(BTreeMap::new()),
                },
                OutputSpec {
                    key: "branch".to_owned(),
                    ty: ValueType::Enum,
                    always: true,
                    label: super::catalogue::I18n(BTreeMap::new()),
                },
            ],
            &format!("{branch_path}/id"),
        );

        let depth = condition_depth + 1;
        if depth > self.limits.max_depth {
            self.error(
                ErrorCode::TooDeep,
                &branch_path,
                format!("condition nesting exceeds {}", self.limits.max_depth),
            );
        }
        if !sequence_is_effective(&condition.then) && !sequence_is_effective(&condition.otherwise) {
            self.error(
                ErrorCode::EmptyCondition,
                &branch_path,
                "both condition branches are ineffective",
            );
        }
        self.collect_sequence(&condition.then, &format!("{branch_path}/then"), depth);
        self.collect_sequence(&condition.otherwise, &format!("{branch_path}/else"), depth);
    }

    fn insert_node(&mut self, id: NodeId, outputs: Vec<OutputSpec>, path: &str) {
        if !valid_node_id(&id.0) {
            self.error(
                ErrorCode::InvalidNodeId,
                path,
                "node ids must match ^[a-z][a-z0-9_]{0,31}$",
            );
        }
        if self.nodes.contains_key(&id) {
            self.error(
                ErrorCode::DuplicateNodeId,
                path,
                format!("node id '{}' is already used", id.0),
            );
            return;
        }
        self.nodes.insert(id, make_node_info(outputs));
    }

    fn compile_trigger(&mut self) -> CompiledTrigger {
        let trigger = &self.definition.trigger;
        let path = "/trigger";
        let Some(descriptor) = self.catalogue.action(&trigger.action) else {
            self.error(
                ErrorCode::UnknownAction,
                "/trigger/action",
                format!("action '{}' is not registered", trigger.action.0),
            );
            return CompiledTrigger {
                action: trigger.action.clone(),
                connection_id: trigger.connection_id.map(|id| id.0),
                params: BTreeMap::new(),
            };
        };
        self.validate_connection(
            trigger.connection_id.map(|id| id.0),
            &descriptor.service,
            "/trigger/connection_id",
        );
        let params = self.compile_params(
            &descriptor.params,
            &trigger.params,
            path,
            &BTreeSet::new(),
            false,
        );
        CompiledTrigger {
            action: trigger.action.clone(),
            connection_id: trigger.connection_id.map(|id| id.0),
            params: params
                .into_iter()
                .filter_map(|(key, value)| match value {
                    ParamInput::Literal(value) => Some((key, value)),
                    _ => None,
                })
                .collect(),
        }
    }

    fn compile_sequence(
        &mut self,
        sequence: &Sequence,
        mut visible: BTreeSet<NodeId>,
        path: &str,
    ) -> CompiledSequence {
        let mut steps = Vec::with_capacity(sequence.steps.len());
        for (index, reaction) in sequence.steps.iter().enumerate() {
            let reaction_path = format!("{path}/steps/{index}");
            let compiled = self.compile_reaction(reaction, &reaction_path, &visible);
            steps.push(compiled);
            visible.insert(reaction.id.clone());
        }

        let branch = sequence.branch.as_deref().map(|condition| {
            let branch_path = format!("{path}/branch");
            let predicate = self.compile_predicate(
                &condition.predicate,
                &format!("{branch_path}/predicate"),
                &visible,
            );
            let mut branch_visible = visible.clone();
            branch_visible.insert(condition.id.clone());
            Box::new(CompiledCondition {
                id: condition.id.clone(),
                predicate,
                then: self.compile_sequence(
                    &condition.then,
                    branch_visible.clone(),
                    &format!("{branch_path}/then"),
                ),
                otherwise: self.compile_sequence(
                    &condition.otherwise,
                    branch_visible,
                    &format!("{branch_path}/else"),
                ),
            })
        });

        CompiledSequence { steps, branch }
    }

    fn compile_reaction(
        &mut self,
        reaction: &ReactionNode,
        path: &str,
        visible: &BTreeSet<NodeId>,
    ) -> CompiledReaction {
        let Some(descriptor) = self.catalogue.reaction(&reaction.reaction) else {
            self.error(
                ErrorCode::UnknownReaction,
                &format!("{path}/reaction"),
                format!("reaction '{}' is not registered", reaction.reaction.0),
            );
            return CompiledReaction {
                id: reaction.id.clone(),
                reaction: reaction.reaction.clone(),
                connection_id: reaction.connection_id.map(|id| id.0),
                params: BTreeMap::new(),
            };
        };
        self.validate_connection(
            reaction.connection_id.map(|id| id.0),
            &descriptor.service,
            &format!("{path}/connection_id"),
        );
        let params = self.compile_params(&descriptor.params, &reaction.params, path, visible, true);
        CompiledReaction {
            id: reaction.id.clone(),
            reaction: reaction.reaction.clone(),
            connection_id: reaction.connection_id.map(|id| id.0),
            params,
        }
    }

    fn compile_params(
        &mut self,
        specs: &[ParamSpec],
        values: &BTreeMap<String, JsonValue>,
        path: &str,
        visible: &BTreeSet<NodeId>,
        allow_templates: bool,
    ) -> BTreeMap<String, ParamInput> {
        let mut compiled = BTreeMap::new();
        let spec_map: BTreeMap<&str, &ParamSpec> =
            specs.iter().map(|spec| (spec.key.as_str(), spec)).collect();

        for (key, value) in values {
            let value_path = format!("{}/params/{}", path, escape_pointer(key));
            let Some(spec) = spec_map.get(key.as_str()).copied() else {
                self.error(
                    ErrorCode::UnknownParam,
                    &value_path,
                    format!("parameter '{key}' is not declared"),
                );
                continue;
            };
            if let Some(input) =
                self.compile_param(spec, value, &value_path, visible, allow_templates)
            {
                compiled.insert(key.clone(), input);
            }
        }

        for spec in specs.iter().filter(|spec| spec.required) {
            if !values.contains_key(&spec.key) {
                self.error(
                    ErrorCode::MissingParam,
                    &format!("{path}/params/{}", escape_pointer(&spec.key)),
                    format!("required parameter '{}' is missing", spec.key),
                );
            }
        }
        compiled
    }

    fn compile_param(
        &mut self,
        spec: &ParamSpec,
        value: &JsonValue,
        path: &str,
        visible: &BTreeSet<NodeId>,
        allow_templates: bool,
    ) -> Option<ParamInput> {
        if let Some(text) = value.as_str() {
            if text.contains("{{") {
                if !allow_templates {
                    self.error(
                        ErrorCode::InvalidTemplate,
                        path,
                        "trigger parameters cannot reference workflow outputs",
                    );
                    return None;
                }
                if !spec.templatable {
                    self.error(
                        ErrorCode::NotTemplatable,
                        path,
                        format!("parameter '{}' does not accept templates", spec.key),
                    );
                    return None;
                }
                let template = match parse_template(text) {
                    Ok(template) => template,
                    Err(error) => {
                        self.error(
                            ErrorCode::InvalidTemplate,
                            path,
                            format!("{} at byte {}", error.message, error.offset),
                        );
                        return None;
                    }
                };
                let references: Vec<KeyPath> = template
                    .0
                    .iter()
                    .filter_map(|segment| match segment {
                        Segment::Ref(reference) => Some(reference.clone()),
                        Segment::Text(_) => None,
                    })
                    .collect();
                for reference in &references {
                    self.validate_reference(reference, visible, path);
                }

                if references.len() == 1 && template.0.len() == 1 {
                    let reference = references[0].clone();
                    if let Some(source_type) = self.reference_type(&reference) {
                        if !types_compatible(&source_type, &spec.ty) {
                            self.error(
                                ErrorCode::TypeMismatch,
                                path,
                                format!(
                                    "output '{}' is incompatible with parameter '{}'",
                                    reference.key, spec.key
                                ),
                            );
                        }
                    }
                    return Some(ParamInput::WholeRef(reference));
                }

                if !matches!(
                    spec.ty,
                    ValueType::String | ValueType::Text | ValueType::Url | ValueType::Email
                ) {
                    self.error(
                        ErrorCode::TypeMismatch,
                        path,
                        "mixed text templates require a string-like parameter",
                    );
                    return None;
                }
                for reference in references {
                    if let Some(source_type) = self.reference_type(&reference) {
                        if !is_string_type(&source_type)
                            && source_type != ValueType::Number
                            && source_type != ValueType::Boolean
                            && source_type != ValueType::DateTime
                        {
                            self.error(
                                ErrorCode::TypeMismatch,
                                path,
                                format!("output '{}' cannot be rendered as text", reference.key),
                            );
                        }
                    }
                }
                return Some(ParamInput::Template(template));
            }
        }

        match json_to_value(value, &spec.ty) {
            Ok(value) => Some(ParamInput::Literal(value)),
            Err(message) => {
                self.error(ErrorCode::InvalidParam, path, message);
                None
            }
        }
    }

    fn compile_predicate(
        &mut self,
        predicate: &Predicate,
        path: &str,
        visible: &BTreeSet<NodeId>,
    ) -> CompiledPredicate {
        match predicate {
            Predicate::All(predicate) => {
                if predicate.all.is_empty() {
                    self.error(
                        ErrorCode::InvalidPredicate,
                        path,
                        "predicate requires at least one clause",
                    );
                }
                CompiledPredicate::All(
                    predicate
                        .all
                        .iter()
                        .enumerate()
                        .map(|(index, clause)| {
                            self.compile_clause(clause, &format!("{path}/all/{index}"), visible)
                        })
                        .collect(),
                )
            }
            Predicate::Any(predicate) => {
                if predicate.any.is_empty() {
                    self.error(
                        ErrorCode::InvalidPredicate,
                        path,
                        "predicate requires at least one clause",
                    );
                }
                CompiledPredicate::Any(
                    predicate
                        .any
                        .iter()
                        .enumerate()
                        .map(|(index, clause)| {
                            self.compile_clause(clause, &format!("{path}/any/{index}"), visible)
                        })
                        .collect(),
                )
            }
        }
    }

    fn compile_clause(
        &mut self,
        clause: &Clause,
        path: &str,
        visible: &BTreeSet<NodeId>,
    ) -> CompiledClause {
        let left = self.compile_operand(&clause.left, &format!("{path}/left"), visible);
        let right = clause
            .right
            .as_ref()
            .map(|operand| self.compile_operand(operand, &format!("{path}/right"), visible));
        let left_type = self.operand_type(&clause.left);
        let right_type = clause
            .right
            .as_ref()
            .and_then(|operand| self.operand_type(operand));
        let needs_right = !matches!(clause.op, Operator::IsEmpty | Operator::IsNotEmpty);
        let mut invalid = clause.right.is_some() != needs_right;
        if let (Some(left_type), Some(right_type)) = (&left_type, &right_type) {
            match clause.op {
                Operator::Equals | Operator::NotEquals => {
                    if !types_compatible(left_type, right_type)
                        && !types_compatible(right_type, left_type)
                    {
                        invalid = true;
                    }
                }
                Operator::Contains
                | Operator::NotContains
                | Operator::StartsWith
                | Operator::EndsWith => {
                    if !is_string_type(left_type) || !is_string_type(right_type) {
                        invalid = true;
                    }
                }
                Operator::Gt | Operator::Gte | Operator::Lt | Operator::Lte => {
                    if left_type != right_type
                        || !matches!(left_type, ValueType::Number | ValueType::DateTime)
                    {
                        invalid = true;
                    }
                }
                Operator::IsEmpty | Operator::IsNotEmpty => {}
            }
        }
        if invalid {
            self.error(
                ErrorCode::InvalidPredicate,
                path,
                "operator is not valid for these operands",
            );
        }
        CompiledClause {
            left,
            op: clause.op,
            right,
        }
    }

    fn compile_operand(
        &mut self,
        operand: &Operand,
        path: &str,
        visible: &BTreeSet<NodeId>,
    ) -> CompiledOperand {
        match operand {
            Operand::Ref(reference) => {
                self.validate_reference(&reference.key_path, visible, path);
                CompiledOperand::Ref(reference.key_path.clone())
            }
            Operand::Literal(literal) => match predicate_literal(&literal.literal) {
                Ok(value) => CompiledOperand::Literal(value),
                Err(message) => {
                    self.error(ErrorCode::InvalidPredicate, path, message);
                    CompiledOperand::Literal(Value::Null)
                }
            },
        }
    }

    fn operand_type(&self, operand: &Operand) -> Option<ValueType> {
        match operand {
            Operand::Ref(reference) => self.reference_type(&reference.key_path),
            Operand::Literal(literal) => infer_literal_type(&literal.literal),
        }
    }

    fn validate_reference(&mut self, reference: &KeyPath, visible: &BTreeSet<NodeId>, path: &str) {
        if !self.nodes.contains_key(&reference.node) {
            self.error(
                ErrorCode::UnknownNode,
                path,
                format!("node '{}' does not exist", reference.node.0),
            );
            return;
        }
        if !visible.contains(&reference.node) {
            self.error(
                ErrorCode::UnreachableReference,
                path,
                format!("node '{}' does not run before this node", reference.node.0),
            );
            return;
        }
        if self.reference_type(reference).is_none() {
            self.error(
                ErrorCode::UnknownOutput,
                path,
                format!(
                    "node '{}' does not publish '{}'",
                    reference.node.0, reference.key
                ),
            );
        }
    }

    fn reference_type(&self, reference: &KeyPath) -> Option<ValueType> {
        self.nodes
            .get(&reference.node)?
            .outputs
            .get(&reference.key)
            .map(|output| output.ty.clone())
    }

    fn validate_connection(
        &mut self,
        connection_id: Option<Uuid>,
        service_id: &ServiceId,
        path: &str,
    ) {
        let Some(service) = self.catalogue.service(service_id) else {
            self.error(
                ErrorCode::InvalidConnection,
                path,
                format!("service '{}' is not registered", service_id.0),
            );
            return;
        };
        let no_scopes: &[String] = &[];
        let required_scopes = match &service.auth {
            AuthKind::OAuth2 { scopes, .. } => scopes.as_slice(),
            AuthKind::None | AuthKind::ApiKey => no_scopes,
        };
        let Some(connection_id) = connection_id else {
            if !matches!(&service.auth, AuthKind::None) {
                self.error(
                    ErrorCode::InvalidConnection,
                    path,
                    "this service requires an active connection",
                );
            }
            return;
        };
        let Some(connection) = self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
        else {
            self.error(
                ErrorCode::InvalidConnection,
                path,
                "connection was not found",
            );
            return;
        };
        if connection.user_id != self.owner_id {
            self.error(
                ErrorCode::InvalidConnection,
                path,
                "connection belongs to another user",
            );
        }
        if &connection.service != service_id {
            self.error(
                ErrorCode::InvalidConnection,
                path,
                "connection belongs to another service",
            );
        }
        if !connection.active {
            self.error(
                ErrorCode::InvalidConnection,
                path,
                "connection is not active",
            );
        }
        if !super::catalogue::supported_scopes(required_scopes, &connection.scopes) {
            self.error(
                ErrorCode::InvalidConnection,
                path,
                "connection lacks required scopes",
            );
        }
    }

    fn error(&mut self, code: ErrorCode, path: &str, message: impl Into<String>) {
        self.errors.push(ValidationError {
            code,
            path: path.to_owned(),
            message: message.into(),
        });
    }
}

fn make_node_info(outputs: Vec<OutputSpec>) -> NodeInfo {
    NodeInfo {
        outputs: outputs
            .into_iter()
            .map(|output| (output.key.clone(), output))
            .collect(),
    }
}

fn valid_node_id(id: &str) -> bool {
    let mut chars = id.chars();
    matches!(chars.next(), Some('a'..='z'))
        && id.len() <= 32
        && chars.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
}

fn sequence_is_effective(sequence: &Sequence) -> bool {
    !sequence.steps.is_empty()
        || sequence.branch.as_deref().is_some_and(|condition| {
            sequence_is_effective(&condition.then) || sequence_is_effective(&condition.otherwise)
        })
}

fn types_compatible(source: &ValueType, target: &ValueType) -> bool {
    source == target || (is_string_type(source) && is_string_type(target))
}

fn is_string_type(value_type: &ValueType) -> bool {
    matches!(
        value_type,
        ValueType::String | ValueType::Text | ValueType::Url | ValueType::Email
    )
}

fn json_to_value(value: &JsonValue, target: &ValueType) -> Result<Value, String> {
    match (target, value) {
        (
            ValueType::String
            | ValueType::Text
            | ValueType::Url
            | ValueType::Email
            | ValueType::Enum,
            JsonValue::String(value),
        ) => Ok(Value::String(value.clone())),
        (ValueType::Number, JsonValue::Number(value)) => value
            .as_f64()
            .map(Value::Number)
            .ok_or_else(|| "number is outside the supported range".to_owned()),
        (ValueType::Boolean, JsonValue::Bool(value)) => Ok(Value::Bool(*value)),
        (ValueType::DateTime, JsonValue::String(value)) => DateTime::parse_from_rfc3339(value)
            .map(|value| Value::DateTime(value.with_timezone(&Utc)))
            .map_err(|_| "datetime must be RFC 3339".to_owned()),
        _ => Err(format!("value does not match parameter type {target:?}")),
    }
}

fn predicate_literal(value: &JsonValue) -> Result<Value, String> {
    match value {
        JsonValue::Null => Ok(Value::Null),
        JsonValue::Bool(value) => Ok(Value::Bool(*value)),
        JsonValue::Number(value) => value
            .as_f64()
            .map(Value::Number)
            .ok_or_else(|| "number is outside the supported range".to_owned()),
        JsonValue::String(value) => {
            if let Ok(value) = DateTime::parse_from_rfc3339(value) {
                Ok(Value::DateTime(value.with_timezone(&Utc)))
            } else {
                Ok(Value::String(value.clone()))
            }
        }
        JsonValue::Array(_) | JsonValue::Object(_) => {
            Err("predicate literals must be scalar".to_owned())
        }
    }
}

fn infer_literal_type(value: &JsonValue) -> Option<ValueType> {
    match value {
        JsonValue::Null => None,
        JsonValue::Bool(_) => Some(ValueType::Boolean),
        JsonValue::Number(_) => Some(ValueType::Number),
        JsonValue::String(value) if DateTime::parse_from_rfc3339(value).is_ok() => {
            Some(ValueType::DateTime)
        }
        JsonValue::String(_) => Some(ValueType::String),
        JsonValue::Array(_) | JsonValue::Object(_) => None,
    }
}

fn escape_pointer(segment: &str) -> String {
    segment.replace('~', "~0").replace('/', "~1")
}
