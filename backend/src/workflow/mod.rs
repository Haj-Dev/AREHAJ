mod catalogue;
mod definition;
mod engine;
mod template;
mod validation;

pub use catalogue::{
    ActionDescriptor, ActionImpl, AuthKind, CatalogueView, ConnectorError, Credentials, Event,
    ExecCtx, HookKind, I18n, OutputSpec, Outputs, ParamSpec, PollResult, PollingAction, Reaction,
    ReactionDescriptor, Registry, ResolvedParams, ServiceDescriptor, ServiceId, Value, ValueType,
    WebhookAction,
};
pub use definition::{
    ActionId, Clause, ConditionNode, ConnectionId, KeyPath, NodeId, Operand, Operator, Predicate,
    ReactionId, ReactionNode, Sequence, TriggerNode, WorkflowDefinition,
};
pub use engine::{
    ExecutionOutcome, ExecutionStep, Executor, ExecutorConfig, RunContext, StepError, StepStatus,
};
pub use template::{parse_template, Segment, Template, TemplateError};
pub use validation::{
    compile, CompiledCondition, CompiledPredicate, CompiledReaction, CompiledSequence,
    CompiledTrigger, CompiledWorkflow, ConnectionSummary, ErrorCode, ParamInput, ValidationError,
    ValidationLimits,
};

#[cfg(test)]
mod tests;
