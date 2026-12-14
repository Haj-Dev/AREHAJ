use super::{ActionId, ReactionId};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ServiceId(pub String);

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct I18n(pub BTreeMap<String, String>);

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum AuthKind {
    None,
    #[serde(rename = "oauth2")]
    OAuth2 {
        provider: String,
        scopes: Vec<String>,
    },
    ApiKey,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceDescriptor {
    pub id: ServiceId,
    pub name: I18n,
    pub auth: AuthKind,
    #[serde(default)]
    pub actions: Vec<ActionDescriptor>,
    #[serde(default)]
    pub reactions: Vec<ReactionDescriptor>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum HookKind {
    Poll { default_interval_s: u64 },
    Webhook,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionDescriptor {
    pub id: ActionId,
    pub service: ServiceId,
    pub version: u32,
    pub description: I18n,
    pub hook: HookKind,
    #[serde(default)]
    pub params: Vec<ParamSpec>,
    #[serde(default)]
    pub outputs: Vec<OutputSpec>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReactionDescriptor {
    pub id: ReactionId,
    pub service: ServiceId,
    pub version: u32,
    pub description: I18n,
    #[serde(default)]
    pub params: Vec<ParamSpec>,
    #[serde(default)]
    pub outputs: Vec<OutputSpec>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    String,
    Text,
    Number,
    Boolean,
    DateTime,
    Url,
    Email,
    Enum,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParamSpec {
    pub key: String,
    #[serde(rename = "type")]
    pub ty: ValueType,
    pub required: bool,
    pub templatable: bool,
    pub label: I18n,
    #[serde(default)]
    pub options: Option<Vec<String>>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputSpec {
    pub key: String,
    #[serde(rename = "type")]
    pub ty: ValueType,
    pub always: bool,
    pub label: I18n,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    DateTime(DateTime<Utc>),
}

pub type Outputs = BTreeMap<String, Value>;
pub type ResolvedParams = BTreeMap<String, Value>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub key: String,
    pub occurred_at: DateTime<Utc>,
    pub payload: Outputs,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PollResult {
    pub events: Vec<Event>,
    pub next: JsonValue,
}

#[derive(Clone, Debug)]
pub struct Credentials {
    pub access_token: String,
    pub refresh_token: Option<String>,
}

pub struct ExecCtx<'a> {
    pub credentials: Option<&'a Credentials>,
    pub trigger_payload: Option<&'a Outputs>,
    pub http: &'a Client,
    pub idempotency_key: Option<String>,
}

#[derive(Clone, Debug)]
pub enum ConnectorError {
    Transient {
        message: String,
        retry_after: Option<std::time::Duration>,
    },
    Permanent {
        message: String,
    },
    AuthRevoked,
}

impl fmt::Display for ConnectorError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transient { message, .. } | Self::Permanent { message } => {
                formatter.write_str(message)
            }
            Self::AuthRevoked => formatter.write_str("authorization was revoked"),
        }
    }
}

impl std::error::Error for ConnectorError {}

#[async_trait]
pub trait Reaction: Send + Sync {
    fn descriptor(&self) -> &ReactionDescriptor;

    async fn execute(
        &self,
        ctx: &ExecCtx<'_>,
        params: ResolvedParams,
    ) -> Result<Outputs, ConnectorError>;
}

#[async_trait]
pub trait PollingAction: Send + Sync {
    fn descriptor(&self) -> &ActionDescriptor;

    async fn init_cursor(
        &self,
        ctx: &ExecCtx<'_>,
        params: &ResolvedParams,
    ) -> Result<JsonValue, ConnectorError>;

    async fn poll(
        &self,
        ctx: &ExecCtx<'_>,
        params: &ResolvedParams,
        cursor: &JsonValue,
    ) -> Result<PollResult, ConnectorError>;
}

#[async_trait]
pub trait WebhookAction: Send + Sync {
    fn descriptor(&self) -> &ActionDescriptor;

    async fn subscribe(
        &self,
        ctx: &ExecCtx<'_>,
        params: &ResolvedParams,
        callback: &str,
    ) -> Result<JsonValue, ConnectorError>;

    async fn unsubscribe(
        &self,
        ctx: &ExecCtx<'_>,
        registration: &JsonValue,
    ) -> Result<(), ConnectorError>;

    fn parse(&self, registration: &JsonValue, request: &[u8])
        -> Result<Vec<Event>, ConnectorError>;
}

#[derive(Clone)]
pub enum ActionImpl {
    Poll(Arc<dyn PollingAction>),
    Webhook(Arc<dyn WebhookAction>),
}

#[derive(Default)]
pub struct Registry {
    services: BTreeMap<ServiceId, ServiceDescriptor>,
    actions: BTreeMap<ActionId, ActionImpl>,
    reactions: BTreeMap<ReactionId, Arc<dyn Reaction>>,
}

pub trait CatalogueView {
    fn service(&self, id: &ServiceId) -> Option<&ServiceDescriptor>;
    fn action(&self, id: &ActionId) -> Option<&ActionDescriptor>;
    fn reaction(&self, id: &ReactionId) -> Option<&ReactionDescriptor>;
    fn actions(&self) -> Vec<&ActionDescriptor>;
    fn reactions(&self) -> Vec<&ReactionDescriptor>;
}

impl Registry {
    pub fn register_service(&mut self, descriptor: ServiceDescriptor) -> Result<(), String> {
        if self.services.contains_key(&descriptor.id) {
            return Err(format!(
                "service '{}' is already registered",
                descriptor.id.0
            ));
        }
        for action in &descriptor.actions {
            if action.service != descriptor.id {
                return Err(format!(
                    "action '{}' declares the wrong service",
                    action.id.0
                ));
            }
            if self.services.values().any(|service| {
                service
                    .actions
                    .iter()
                    .any(|existing| existing.id == action.id)
            }) {
                return Err(format!("action '{}' is already registered", action.id.0));
            }
        }
        for reaction in &descriptor.reactions {
            if reaction.service != descriptor.id {
                return Err(format!(
                    "reaction '{}' declares the wrong service",
                    reaction.id.0
                ));
            }
            if self.services.values().any(|service| {
                service
                    .reactions
                    .iter()
                    .any(|existing| existing.id == reaction.id)
            }) {
                return Err(format!(
                    "reaction '{}' is already registered",
                    reaction.id.0
                ));
            }
        }
        self.services.insert(descriptor.id.clone(), descriptor);
        Ok(())
    }

    pub fn register_action(&mut self, action: ActionImpl) -> Result<(), String> {
        let descriptor = match &action {
            ActionImpl::Poll(action) => action.descriptor(),
            ActionImpl::Webhook(action) => action.descriptor(),
        };
        let hook_matches = matches!(
            (&descriptor.hook, &action),
            (HookKind::Poll { .. }, ActionImpl::Poll(_))
                | (HookKind::Webhook, ActionImpl::Webhook(_))
        );
        if !hook_matches {
            return Err(format!(
                "action '{}' implementation does not match its hook kind",
                descriptor.id.0
            ));
        }
        let declared = self
            .services
            .get(&descriptor.service)
            .and_then(|service| service.actions.iter().find(|item| item.id == descriptor.id));
        if declared != Some(descriptor) {
            return Err(format!(
                "action '{}' does not match a registered service descriptor",
                descriptor.id.0
            ));
        }
        if self.actions.contains_key(&descriptor.id) {
            return Err(format!(
                "action '{}' is already registered",
                descriptor.id.0
            ));
        }
        self.actions.insert(descriptor.id.clone(), action);
        Ok(())
    }

    pub fn register_reaction(&mut self, reaction: Arc<dyn Reaction>) -> Result<(), String> {
        let descriptor = reaction.descriptor();
        let id = descriptor.id.clone();
        let declared = self.services.get(&descriptor.service).and_then(|service| {
            service
                .reactions
                .iter()
                .find(|item| item.id == descriptor.id)
        });
        if declared != Some(descriptor) {
            return Err(format!(
                "reaction '{}' does not match a registered service descriptor",
                descriptor.id.0
            ));
        }
        if self.reactions.contains_key(&id) {
            return Err(format!("reaction '{}' is already registered", id.0));
        }
        self.reactions.insert(id, reaction);
        Ok(())
    }

    pub fn service_catalogue(&self) -> Vec<ServiceDescriptor> {
        self.services
            .values()
            .map(|service| {
                let mut service = service.clone();
                service.actions.retain(|descriptor| {
                    matches!(
                        self.actions.get(&descriptor.id),
                        Some(ActionImpl::Poll(action)) if action.descriptor() == descriptor
                    ) || matches!(
                        self.actions.get(&descriptor.id),
                        Some(ActionImpl::Webhook(action)) if action.descriptor() == descriptor
                    )
                });
                service.reactions.retain(|descriptor| {
                    self.reactions
                        .get(&descriptor.id)
                        .is_some_and(|reaction| reaction.descriptor() == descriptor)
                });
                service
            })
            .collect()
    }

    pub fn action_impl(&self, id: &ActionId) -> Option<&ActionImpl> {
        self.actions.get(id)
    }

    pub fn reaction_impl(&self, id: &ReactionId) -> Option<&Arc<dyn Reaction>> {
        self.reactions.get(id)
    }

    fn service_for_action(&self, id: &ActionId) -> Option<&ServiceDescriptor> {
        self.services
            .values()
            .find(|service| service.actions.iter().any(|action| &action.id == id))
    }

    fn service_for_reaction(&self, id: &ReactionId) -> Option<&ServiceDescriptor> {
        self.services
            .values()
            .find(|service| service.reactions.iter().any(|reaction| &reaction.id == id))
    }
}

impl CatalogueView for Registry {
    fn service(&self, id: &ServiceId) -> Option<&ServiceDescriptor> {
        self.services.get(id)
    }

    fn action(&self, id: &ActionId) -> Option<&ActionDescriptor> {
        let implementation = self.actions.get(id)?;
        self.service_for_action(id)?.actions.iter().find(|action| {
            &action.id == id
                && match implementation {
                    ActionImpl::Poll(implementation) => implementation.descriptor() == *action,
                    ActionImpl::Webhook(implementation) => implementation.descriptor() == *action,
                }
        })
    }

    fn reaction(&self, id: &ReactionId) -> Option<&ReactionDescriptor> {
        let implementation = self.reactions.get(id)?;
        self.service_for_reaction(id)?
            .reactions
            .iter()
            .find(|reaction| &reaction.id == id && implementation.descriptor() == *reaction)
    }

    fn actions(&self) -> Vec<&ActionDescriptor> {
        self.services
            .values()
            .flat_map(|service| &service.actions)
            .filter(|descriptor| {
                matches!(
                    self.actions.get(&descriptor.id),
                    Some(ActionImpl::Poll(action)) if action.descriptor() == *descriptor
                ) || matches!(
                    self.actions.get(&descriptor.id),
                    Some(ActionImpl::Webhook(action)) if action.descriptor() == *descriptor
                )
            })
            .collect()
    }

    fn reactions(&self) -> Vec<&ReactionDescriptor> {
        self.services
            .values()
            .flat_map(|service| &service.reactions)
            .filter(|descriptor| {
                self.reactions
                    .get(&descriptor.id)
                    .is_some_and(|reaction| reaction.descriptor() == *descriptor)
            })
            .collect()
    }
}

pub fn supported_scopes(required: &[String], granted: &[String]) -> bool {
    let granted: BTreeSet<&str> = granted.iter().map(String::as_str).collect();
    required
        .iter()
        .all(|scope| granted.contains(scope.as_str()))
}
