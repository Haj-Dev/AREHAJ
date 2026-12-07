use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NodeId(pub String);

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ActionId(pub String);

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ReactionId(pub String);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ConnectionId(pub Uuid);

#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct KeyPath {
    pub node: NodeId,
    pub key: String,
}

impl TryFrom<String> for KeyPath {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let (node, key) = value
            .split_once('.')
            .ok_or_else(|| "a reference must have the form node_id.output_key".to_owned())?;
        if node.is_empty() || key.is_empty() || key.contains('.') {
            return Err("a reference must have the form node_id.output_key".to_owned());
        }
        Ok(Self {
            node: NodeId(node.to_owned()),
            key: key.to_owned(),
        })
    }
}

impl From<KeyPath> for String {
    fn from(value: KeyPath) -> Self {
        format!("{}.{}", value.node.0, value.key)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowDefinition {
    pub schema_version: u32,
    pub trigger: TriggerNode,
    pub body: Sequence,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sequence {
    #[serde(default)]
    pub steps: Vec<ReactionNode>,
    #[serde(default)]
    pub branch: Option<Box<ConditionNode>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TriggerNode {
    pub action: ActionId,
    #[serde(default)]
    pub connection_id: Option<ConnectionId>,
    #[serde(default)]
    pub params: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReactionNode {
    pub id: NodeId,
    pub reaction: ReactionId,
    #[serde(default)]
    pub connection_id: Option<ConnectionId>,
    #[serde(default)]
    pub params: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConditionNode {
    pub id: NodeId,
    pub predicate: Predicate,
    #[serde(default)]
    pub then: Sequence,
    #[serde(default, rename = "else")]
    pub otherwise: Sequence,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Predicate {
    All(AllPredicate),
    Any(AnyPredicate),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AllPredicate {
    pub all: Vec<Clause>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnyPredicate {
    pub any: Vec<Clause>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clause {
    pub left: Operand,
    pub op: Operator,
    #[serde(default)]
    pub right: Option<Operand>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Operand {
    Ref(ReferenceOperand),
    Literal(LiteralOperand),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReferenceOperand {
    #[serde(rename = "ref")]
    pub key_path: KeyPath,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiteralOperand {
    pub literal: Value,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operator {
    Equals,
    NotEquals,
    Contains,
    NotContains,
    StartsWith,
    EndsWith,
    Gt,
    Gte,
    Lt,
    Lte,
    IsEmpty,
    IsNotEmpty,
}
