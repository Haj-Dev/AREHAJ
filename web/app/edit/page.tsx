import { useCallback, useEffect, useMemo, useState } from "react";
import {
  createWorkflow,
  getWorkflowCatalogue,
  getWorkflow,
  listConnections,
  updateWorkflow,
  type WorkflowConnection,
  type WorkflowDefinition,
  type WorkflowNodeDescriptor,
  type WorkflowOperator,
  type WorkflowSequence,
  type WorkflowService,
  type WorkflowView,
} from "../lib/api";
import { openGoogleOAuthPopup } from "../lib/oauth";

type NodeKind = "action" | "reaction" | "condition";
type ReactionNode = {
  id: string;
  descriptor: WorkflowNodeDescriptor;
  params: Record<string, unknown>;
  connectionId: string;
};
type ConditionNode = {
  id: string;
  outputRef: string;
  operator: WorkflowOperator;
  value: string;
  then: ReactionNode[];
  otherwise: ReactionNode[];
};

function localizedText(
  values: Record<string, string> | undefined,
  fallback: string,
) {
  return values?.en ?? values?.fr ?? Object.values(values ?? {})[0] ?? fallback;
}

function hydrateWorkflow(workflow: WorkflowView, services: WorkflowService[]) {
  const action = services
    .flatMap((service) => service.actions)
    .find((item) => item.id === workflow.definition.trigger.action);
  if (!action) {
    throw new Error(
      `Trigger "${workflow.definition.trigger.action}" is unavailable.`,
    );
  }

  function hydrateSteps(
    sequence: WorkflowSequence,
    allowBranch = false,
  ): ReactionNode[] {
    if (sequence.branch && !allowBranch) {
      throw new Error(
        "This workflow contains nested conditions that the editor cannot edit yet.",
      );
    }
    return sequence.steps.map((step) => {
      const descriptor = services
        .flatMap((service) => service.reactions)
        .find((item) => item.id === step.reaction);
      if (!descriptor) {
        throw new Error(`Action "${step.reaction}" is unavailable.`);
      }
      return {
        id: step.id,
        descriptor,
        params: step.params,
        connectionId: step.connection_id ?? "",
      };
    });
  }

  const steps = hydrateSteps(workflow.definition.body, true);
  let condition: ConditionNode | null = null;
  const branch = workflow.definition.body.branch;
  if (branch) {
    const clauses =
      "all" in branch.predicate ? branch.predicate.all : branch.predicate.any;
    if (clauses.length !== 1) {
      throw new Error(
        "This workflow condition has multiple rules that the editor cannot edit yet.",
      );
    }
    const [clause] = clauses;
    if (!("ref" in clause.left)) {
      throw new Error(
        "This workflow condition uses a literal field that the editor cannot edit yet.",
      );
    }
    let value = "";
    if (clause.right) {
      if (!("literal" in clause.right)) {
        throw new Error(
          "This workflow condition uses a field comparison that the editor cannot edit yet.",
        );
      }
      value = String(clause.right.literal ?? "");
    }
    condition = {
      id: branch.id,
      outputRef: clause.left.ref,
      operator: clause.op,
      value,
      then: hydrateSteps(branch.then),
      otherwise: hydrateSteps(branch.else),
    };
  }

  const nodeIds = [
    ...steps.map((step) => step.id),
    ...(condition
      ? [
          condition.id,
          ...condition.then.map((step) => step.id),
          ...condition.otherwise.map((step) => step.id),
        ]
      : []),
  ];
  const nextId =
    nodeIds.reduce((max, id) => {
      const match = id.match(/^node_(\d+)$/);
      return match ? Math.max(max, Number(match[1])) : max;
    }, 0) + 1;

  return {
    name: workflow.name,
    trigger: action,
    triggerParams: workflow.definition.trigger.params,
    triggerConnection: workflow.definition.trigger.connection_id ?? "",
    steps,
    condition,
    nextId,
  };
}

export default function EditWorkflow({
  onBack,
  workflowId,
}: {
  onBack?: () => void;
  workflowId?: string;
}) {
  const [services, setServices] = useState<WorkflowService[]>([]);
  const [connections, setConnections] = useState<WorkflowConnection[]>([]);
  const [catalogueError, setCatalogueError] = useState("");
  const [connectionError, setConnectionError] = useState("");
  const [refreshingConnections, setRefreshingConnections] = useState(false);
  const [name, setName] = useState("");
  const [trigger, setTrigger] = useState<WorkflowNodeDescriptor | null>(null);
  const [triggerParams, setTriggerParams] = useState<Record<string, unknown>>(
    {},
  );
  const [triggerConnection, setTriggerConnection] = useState("");
  const [steps, setSteps] = useState<ReactionNode[]>([]);
  const [condition, setCondition] = useState<ConditionNode | null>(null);
  const [activeBranch, setActiveBranch] = useState<"main" | "then" | "else">(
    "main",
  );
  const [selected, setSelected] = useState("trigger");
  const [activeTab, setActiveTab] = useState<NodeKind>("action");
  const [nextId, setNextId] = useState(1);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [workflowLoading, setWorkflowLoading] = useState(Boolean(workflowId));
  const [workflowLoadError, setWorkflowLoadError] = useState("");

  const applyConnections = useCallback(
    (nextConnections: WorkflowConnection[]) => {
      setConnections(nextConnections);
      const activeConnection = (serviceId: string) =>
        nextConnections.find(
          (connection) =>
            connection.service === serviceId && connection.status === "active",
        )?.id ?? "";
      setTriggerConnection(
        (current) =>
          current || (trigger ? activeConnection(trigger.service) : ""),
      );
      const addConnectionIfMissing = (node: ReactionNode): ReactionNode => ({
        ...node,
        connectionId:
          node.connectionId || activeConnection(node.descriptor.service),
      });
      setSteps((current) => current.map(addConnectionIfMissing));
      setCondition((current) =>
        current
          ? {
              ...current,
              then: current.then.map(addConnectionIfMissing),
              otherwise: current.otherwise.map(addConnectionIfMissing),
            }
          : current,
      );
    },
    [trigger],
  );

  useEffect(() => {
    let active = true;

    async function loadEditor() {
      try {
        const catalogue = await getWorkflowCatalogue();
        if (!active) return;
        setServices(catalogue);
        if (!workflowId) return;

        const workflow = await getWorkflow(workflowId);
        if (!active) return;
        const hydrated = hydrateWorkflow(workflow, catalogue);
        setName(hydrated.name);
        setTrigger(hydrated.trigger);
        setTriggerParams(hydrated.triggerParams);
        setTriggerConnection(hydrated.triggerConnection);
        setSteps(hydrated.steps);
        setCondition(hydrated.condition);
        setNextId(hydrated.nextId);
      } catch (reason: unknown) {
        console.error(reason);
        if (active) {
          if (workflowId) {
            setWorkflowLoadError(
              reason instanceof Error
                ? reason.message
                : "Couldn't load this workflow.",
            );
          } else {
            setCatalogueError(
              reason instanceof Error
                ? reason.message
                : "Couldn't load workflow blocks.",
            );
          }
        }
      } finally {
        if (active) setWorkflowLoading(false);
      }
    }

    void loadEditor();
    return () => {
      active = false;
    };
  }, [workflowId]);

  useEffect(() => {
    let active = true;
    const loadConnections = () => {
      void listConnections()
        .then((userConnections) => {
          if (active) {
            applyConnections(userConnections);
            setConnectionError("");
          }
        })
        .catch((reason: unknown) => {
          console.error(reason);
          if (active) {
            setConnectionError(
              reason instanceof Error
                ? reason.message
                : "Couldn't load connected accounts.",
            );
          }
        });
    };
    loadConnections();
    window.addEventListener("focus", loadConnections);
    return () => {
      active = false;
      window.removeEventListener("focus", loadConnections);
    };
  }, [applyConnections]);

  const actions = useMemo(
    () => services.flatMap((service) => service.actions),
    [services],
  );
  const reactions = useMemo(
    () => services.flatMap((service) => service.reactions),
    [services],
  );
  const selectedNode =
    selected === "trigger"
      ? trigger
      : ([
          ...steps,
          ...(condition?.then ?? []),
          ...(condition?.otherwise ?? []),
        ].find((node) => node.id === selected)?.descriptor ?? null);
  const selectedParams =
    selected === "trigger"
      ? triggerParams
      : ([
          ...steps,
          ...(condition?.then ?? []),
          ...(condition?.otherwise ?? []),
        ].find((node) => node.id === selected)?.params ?? {});
  const selectedConnection =
    selected === "trigger"
      ? triggerConnection
      : ([
          ...steps,
          ...(condition?.then ?? []),
          ...(condition?.otherwise ?? []),
        ].find((node) => node.id === selected)?.connectionId ?? "");
  const outputs = [
    ...(trigger?.outputs ?? []).map((output) => ({
      nodeId: "trigger",
      ...output,
    })),
    ...[
      ...steps,
      ...(condition?.then ?? []),
      ...(condition?.otherwise ?? []),
    ].flatMap((node) =>
      (node.descriptor.outputs ?? []).map((output) => ({
        nodeId: node.id,
        ...output,
      })),
    ),
  ];
  const conditionOutput = outputs.find(
    (output) => `${output.nodeId}.${output.key}` === condition?.outputRef,
  );
  const selectedAuth = services.find(
    (service) => service.id === selectedNode?.service,
  )?.auth;
  const selectedRequiresConnection = Boolean(
    selectedAuth && selectedAuth.kind !== "none",
  );
  const canConnectGoogle =
    selectedAuth?.kind === "oauth2" && selectedAuth.provider === "google";

  function getConnectionsFor(serviceId: string) {
    return connections.filter(
      (connection) =>
        connection.service === serviceId && connection.status === "active",
    );
  }

  async function refreshConnections() {
    setRefreshingConnections(true);
    setConnectionError("");
    try {
      applyConnections(await listConnections());
    } catch (reason: unknown) {
      console.error(reason);
      setConnectionError(
        reason instanceof Error
          ? reason.message
          : "Couldn't refresh connected accounts.",
      );
    } finally {
      setRefreshingConnections(false);
    }
  }

  function chooseAction(descriptor: WorkflowNodeDescriptor) {
    setTrigger(descriptor);
    setTriggerParams({});
    setTriggerConnection(getConnectionsFor(descriptor.service)[0]?.id ?? "");
    setCondition((current) =>
      current && !current.outputRef && descriptor.outputs?.length
        ? { ...current, outputRef: `trigger.${descriptor.outputs[0].key}` }
        : current,
    );
    setSelected("trigger");
  }

  function addReaction(
    descriptor: WorkflowNodeDescriptor,
    branch = activeBranch,
  ) {
    if (branch === "main" && condition) return;
    const id = `node_${nextId}`;
    setNextId((current) => current + 1);
    const node: ReactionNode = {
      id,
      descriptor,
      params: {},
      connectionId: getConnectionsFor(descriptor.service)[0]?.id ?? "",
    };
    if (branch === "then" || branch === "else") {
      setCondition((current) => {
        if (!current) return current;
        return branch === "then"
          ? { ...current, then: [...current.then, node] }
          : { ...current, otherwise: [...current.otherwise, node] };
      });
    } else {
      setSteps((current) => [...current, node]);
    }
    setSelected(id);
  }

  function addCondition() {
    if (condition) return;
    const id = `node_${nextId}`;
    setNextId((current) => current + 1);
    const firstOutput = outputs[0];
    setCondition({
      id,
      outputRef: firstOutput ? `${firstOutput.nodeId}.${firstOutput.key}` : "",
      operator: "equals",
      value: "",
      then: [],
      otherwise: [],
    });
    setSelected(id);
    setActiveBranch("then");
  }

  function handleDrop(
    event: React.DragEvent,
    branch: "main" | "then" | "else",
  ) {
    event.preventDefault();
    const kind = event.dataTransfer.getData(
      "application/arehaj-node-kind",
    ) as NodeKind;
    const id = event.dataTransfer.getData("application/arehaj-node-id");
    if (kind === "action") {
      const action = actions.find((item) => item.id === id);
      if (action) chooseAction(action);
    } else if (kind === "reaction") {
      const reaction = reactions.find((item) => item.id === id);
      if (reaction) addReaction(reaction, branch);
    } else if (kind === "condition" && branch === "main") {
      addCondition();
    }
  }

  function updateSelectedParam(key: string, value: unknown) {
    if (selected === "trigger") {
      setTriggerParams((current) => ({ ...current, [key]: value }));
      return;
    }
    const updateNode = (node: ReactionNode) =>
      node.id === selected
        ? { ...node, params: { ...node.params, [key]: value } }
        : node;
    setSteps((current) => current.map(updateNode));
    setCondition((current) =>
      current
        ? {
            ...current,
            then: current.then.map(updateNode),
            otherwise: current.otherwise.map(updateNode),
          }
        : current,
    );
  }

  function updateSelectedConnection(value: string) {
    if (selected === "trigger") {
      setTriggerConnection(value);
      return;
    }
    const updateNode = (node: ReactionNode) =>
      node.id === selected ? { ...node, connectionId: value } : node;
    setSteps((current) => current.map(updateNode));
    setCondition((current) =>
      current
        ? {
            ...current,
            then: current.then.map(updateNode),
            otherwise: current.otherwise.map(updateNode),
          }
        : current,
    );
  }

  function deleteSelectedNode() {
    if (selected === "trigger") {
      setTrigger(null);
      setTriggerParams({});
      setTriggerConnection("");
      setCondition((current) =>
        current?.outputRef.startsWith("trigger.")
          ? { ...current, outputRef: "" }
          : current,
      );
      setSelected("");
      return;
    }

    if (condition && selected === condition.id) {
      setCondition(null);
      setActiveBranch("main");
      setSelected("");
      return;
    }

    const nodeToDelete = [
      ...steps,
      ...(condition?.then ?? []),
      ...(condition?.otherwise ?? []),
    ].find((node) => node.id === selected);
    if (!nodeToDelete) return;

    setSteps((current) => current.filter((node) => node.id !== selected));
    setCondition((current) =>
      current
        ? {
            ...current,
            outputRef: current.outputRef.startsWith(`${selected}.`)
              ? ""
              : current.outputRef,
            then: current.then.filter((node) => node.id !== selected),
            otherwise: current.otherwise.filter((node) => node.id !== selected),
          }
        : current,
    );
    setSelected("");
  }

  function definition(): WorkflowDefinition {
    const makeSteps = (nodes: ReactionNode[]) =>
      nodes.map((node) => ({
        id: node.id,
        reaction: node.descriptor.id,
        ...(node.connectionId ? { connection_id: node.connectionId } : {}),
        params: node.params,
      }));
    return {
      schema_version: 1,
      trigger: {
        action: trigger!.id,
        ...(triggerConnection ? { connection_id: triggerConnection } : {}),
        params: triggerParams,
      },
      body: {
        steps: makeSteps(steps),
        ...(condition
          ? {
              branch: {
                id: condition.id,
                predicate: {
                  all: [
                    {
                      left: { ref: condition.outputRef },
                      op: condition.operator,
                      ...(condition.operator === "is_empty" ||
                      condition.operator === "is_not_empty"
                        ? {}
                        : {
                            right: {
                              literal:
                                conditionOutput?.type === "number" &&
                                condition.value !== ""
                                  ? Number(condition.value)
                                  : conditionOutput?.type === "boolean"
                                    ? condition.value === "true"
                                    : condition.value,
                            },
                          }),
                    },
                  ],
                },
                then: { steps: makeSteps(condition.then) },
                else: { steps: makeSteps(condition.otherwise) },
              },
            }
          : {}),
      },
    };
  }

  async function saveWorkflow(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setError("");
    if (workflowLoading || workflowLoadError) return;
    if (!trigger) {
      setError("Choose a trigger from the menu before saving.");
      return;
    }
    if (!name.trim()) {
      setError("Give your workflow a name before saving.");
      return;
    }
    if (condition && !conditionOutput) {
      setError("Choose an available field for your condition.");
      return;
    }
    if (
      condition &&
      !["is_empty", "is_not_empty"].includes(condition.operator) &&
      !condition.value
    ) {
      setError("Enter a value for your condition.");
      return;
    }
    const connectionRequiredNode = [
      ...(trigger
        ? [
            {
              id: "trigger",
              descriptor: trigger,
              connectionId: triggerConnection,
            },
          ]
        : []),
      ...[
        ...steps,
        ...(condition?.then ?? []),
        ...(condition?.otherwise ?? []),
      ],
    ].find((node) => {
      const service = services.find(
        (item) => item.id === node.descriptor.service,
      );
      return service?.auth.kind !== "none" && !node.connectionId;
    });
    if (connectionRequiredNode) {
      const service = services.find(
        (item) => item.id === connectionRequiredNode.descriptor.service,
      );
      setSelected(connectionRequiredNode.id);
      setError(
        `Connect an active ${service ? localizedText(service.name, service.id) : "service"} account before saving.`,
      );
      return;
    }
    if (
      steps.length === 0 &&
      !condition?.then.length &&
      !condition?.otherwise.length
    ) {
      setError("Add at least one action to a branch before saving.");
      return;
    }
    const configuredNodes = [
      ...(trigger ? [{ descriptor: trigger, params: triggerParams }] : []),
      ...[
        ...steps,
        ...(condition?.then ?? []),
        ...(condition?.otherwise ?? []),
      ],
    ];
    const incompleteNode = configuredNodes.find(({ descriptor, params }) =>
      descriptor.params.some(
        (parameter) =>
          parameter.required &&
          (params[parameter.key] === undefined || params[parameter.key] === ""),
      ),
    );
    if (incompleteNode) {
      setError(
        `Complete the required fields for ${localizedText(incompleteNode.descriptor.description, incompleteNode.descriptor.id)}.`,
      );
      return;
    }
    setSaving(true);
    try {
      if (workflowId) {
        await updateWorkflow(workflowId, name.trim(), definition());
      } else {
        await createWorkflow(name.trim(), definition());
      }
      onBack?.();
      if (!onBack) window.location.assign("/dashboard");
    } catch (reason: unknown) {
      console.error(reason);
      setError(
        reason instanceof Error
          ? reason.message
          : "Couldn't save this workflow.",
      );
    } finally {
      setSaving(false);
    }
  }

  function renderSequence(
    nodes: ReactionNode[],
    branch: "main" | "then" | "else",
  ) {
    return (
      <div
        className={`editor-dropzone ${activeBranch === branch ? "is-current" : ""}`}
        onDragOver={(event) => event.preventDefault()}
        onDrop={(event) => handleDrop(event, branch)}
        onClick={() => setActiveBranch(branch)}
        aria-label={`${branch} workflow steps`}
      >
        {nodes.map((node) => (
          <div className="editor-flow-item" key={node.id}>
            <div className="editor-connector" aria-hidden="true" />
            <button
              type="button"
              className={`editor-node editor-reaction ${selected === node.id ? "is-selected" : ""}`}
              onClick={(event) => {
                event.stopPropagation();
                setSelected(node.id);
              }}
            >
              <span className="editor-node-icon" aria-hidden="true">
                ↗
              </span>
              <span className="editor-node-copy">
                <small>THEN</small>
                <strong>
                  {localizedText(
                    node.descriptor.description,
                    node.descriptor.id,
                  )}
                </strong>
                <span>{node.descriptor.service}</span>
              </span>
              <span className="editor-node-menu" aria-hidden="true">
                •••
              </span>
            </button>
          </div>
        ))}
        {nodes.length === 0 && (
          <p className="editor-drop-hint">
            Drop an action here, or choose one from the menu
          </p>
        )}
      </div>
    );
  }

  return (
    <div className="workflow-editor">
      <header className="editor-header">
        <button
          type="button"
          className="editor-back"
          onClick={onBack ?? (() => window.location.assign("/dashboard"))}
        >
          <span aria-hidden="true">←</span> Workflows
        </button>
        <div className="editor-header-center">
          <span className="editor-brand-mark">A</span>
          <span>{workflowId ? "EDIT WORKFLOW" : "WORKFLOW BUILDER"}</span>
        </div>
        <form className="editor-header-actions" onSubmit={saveWorkflow}>
          <button
            type="button"
            className="editor-cancel"
            onClick={onBack ?? (() => window.location.assign("/dashboard"))}
          >
            Cancel
          </button>
          <button
            type="submit"
            className="editor-save"
            disabled={saving || workflowLoading || Boolean(workflowLoadError)}
          >
            {saving ? "Saving…" : workflowId ? "Save changes" : "Save workflow"}
          </button>
        </form>
      </header>

      <main className="editor-main">
        <section className="editor-workspace" aria-label="Workflow canvas">
          <div className="editor-canvas-heading">
            <div>
              <p className="editor-eyebrow">
                {workflowId ? "EDIT YOUR WORKFLOW" : "YOUR WORKFLOW"}
              </p>
              <input
                className="editor-name"
                aria-label="Workflow name"
                placeholder="Untitled workflow"
                value={name}
                onChange={(event) => setName(event.target.value)}
              />
              <p className="editor-subtitle">
                Build an automation, one step at a time.
              </p>
            </div>
            <span className="editor-draft-badge">
              <span /> DRAFT
            </span>
          </div>

          <div className="editor-canvas">
            <div className="editor-grid" aria-hidden="true" />
            <div className="editor-flow">
              {workflowLoading && (
                <p className="editor-note">Loading workflow…</p>
              )}
              {workflowLoadError && (
                <p className="editor-load-error" role="alert">
                  {workflowLoadError}
                </p>
              )}
              <button
                type="button"
                className={`editor-node editor-trigger ${selected === "trigger" ? "is-selected" : ""}`}
                onClick={() => setSelected("trigger")}
                onDragOver={(event) => event.preventDefault()}
                onDrop={(event) => handleDrop(event, "main")}
              >
                <span className="editor-node-icon" aria-hidden="true">
                  ⚡
                </span>
                <span className="editor-node-copy">
                  <small>WHEN THIS HAPPENS</small>
                  <strong>
                    {trigger
                      ? localizedText(trigger.description, trigger.id)
                      : "Choose a trigger"}
                  </strong>
                  <span>{trigger?.service ?? "Start with an event"}</span>
                </span>
                <span className="editor-node-menu" aria-hidden="true">
                  •••
                </span>
              </button>

              {renderSequence(steps, "main")}

              {condition && (
                <>
                  <div className="editor-flow-item">
                    <div className="editor-connector" aria-hidden="true" />
                    <button
                      type="button"
                      className="editor-node editor-condition"
                      onClick={() => setSelected(condition.id)}
                    >
                      <span className="editor-node-icon" aria-hidden="true">
                        ◇
                      </span>
                      <span className="editor-node-copy">
                        <small>CHECK IF</small>
                        <strong>Condition</strong>
                        <span>Choose a path based on your data</span>
                      </span>
                    </button>
                  </div>
                  <div className="editor-branches">
                    <section className="editor-branch editor-branch-then">
                      <h3>
                        <span>✓</span> If true
                      </h3>
                      {renderSequence(condition.then, "then")}
                    </section>
                    <section className="editor-branch editor-branch-else">
                      <h3>
                        <span>↘</span> If false
                      </h3>
                      {renderSequence(condition.otherwise, "else")}
                    </section>
                  </div>
                </>
              )}

              {!condition && (
                <div
                  className={`editor-add-area ${activeBranch === "main" ? "is-current" : ""}`}
                  onDragOver={(event) => event.preventDefault()}
                  onDrop={(event) => handleDrop(event, "main")}
                  onClick={() => setActiveBranch("main")}
                >
                  <span className="editor-connector" aria-hidden="true" />
                  <p>Drop an action or condition to continue</p>
                </div>
              )}
              <div className="editor-end-marker">
                <span /> END OF WORKFLOW
              </div>
            </div>
            <div className="editor-zoom-controls" aria-label="Canvas controls">
              <button type="button" aria-label="Zoom in">
                +
              </button>
              <button type="button" aria-label="Zoom out">
                −
              </button>
              <button type="button" aria-label="Fit canvas">
                ⌗
              </button>
            </div>
          </div>
        </section>

        <aside className="editor-sidebar">
          {selected === condition?.id && condition ? (
            <div className="editor-inspector">
              <div className="editor-sidebar-title">
                <div>
                  <p className="editor-eyebrow">CONFIGURE LOGIC</p>
                  <h2>Condition</h2>
                </div>
                <button
                  type="button"
                  className="editor-close"
                  aria-label="Close settings"
                  onClick={() => setSelected("")}
                >
                  ×
                </button>
              </div>
              <p className="editor-inspector-service">
                Choose a field and the value it should match.
              </p>
              <button
                type="button"
                className="editor-delete-button"
                onClick={deleteSelectedNode}
              >
                Delete condition
              </button>
              <p className="editor-delete-help">
                This also removes actions inside its branches.
              </p>
              <label className="editor-field">
                Field
                <select
                  required
                  value={condition.outputRef}
                  onChange={(event) =>
                    setCondition((current) =>
                      current
                        ? { ...current, outputRef: event.target.value }
                        : current,
                    )
                  }
                >
                  <option value="">Choose an output…</option>
                  {outputs.map((output) => (
                    <option
                      key={`${output.nodeId}.${output.key}`}
                      value={`${output.nodeId}.${output.key}`}
                    >
                      {localizedText(output.label, output.key)} ·{" "}
                      {output.nodeId}
                    </option>
                  ))}
                </select>
              </label>
              {!outputs.length && (
                <p className="editor-note">
                  Add a trigger that provides outputs to use this condition.
                </p>
              )}
              <label className="editor-field">
                Operator
                <select
                  value={condition.operator}
                  onChange={(event) =>
                    setCondition((current) =>
                      current
                        ? {
                            ...current,
                            operator: event.target
                              .value as ConditionNode["operator"],
                          }
                        : current,
                    )
                  }
                >
                  <option value="equals">Equals</option>
                  <option value="not_equals">Does not equal</option>
                  <option value="contains">Contains</option>
                  <option value="not_contains">Does not contain</option>
                  <option value="starts_with">Starts with</option>
                  <option value="ends_with">Ends with</option>
                  <option value="gt">Greater than</option>
                  <option value="gte">Greater than or equal</option>
                  <option value="lt">Less than</option>
                  <option value="lte">Less than or equal</option>
                  <option value="is_empty">Is empty</option>
                  <option value="is_not_empty">Is not empty</option>
                </select>
              </label>
              {!["is_empty", "is_not_empty"].includes(condition.operator) && (
                <label className="editor-field">
                  Value
                  <input
                    type={
                      conditionOutput?.type === "number" ? "number" : "text"
                    }
                    value={condition.value}
                    onChange={(event) =>
                      setCondition((current) =>
                        current
                          ? { ...current, value: event.target.value }
                          : current,
                      )
                    }
                    required
                    placeholder="Value to compare"
                  />
                </label>
              )}
              {condition.outputRef &&
                !outputs.some(
                  (output) =>
                    `${output.nodeId}.${output.key}` === condition.outputRef,
                ) && (
                  <p className="editor-note">
                    Choose an available field before saving.
                  </p>
                )}
            </div>
          ) : selectedNode ? (
            <div className="editor-inspector">
              <div className="editor-sidebar-title">
                <div>
                  <p className="editor-eyebrow">CONFIGURE STEP</p>
                  <h2>
                    {localizedText(selectedNode.description, selectedNode.id)}
                  </h2>
                </div>
                <button
                  type="button"
                  className="editor-close"
                  aria-label="Close settings"
                  onClick={() => setSelected("")}
                >
                  ×
                </button>
              </div>
              <p className="editor-inspector-service">
                {selectedNode.service} ·{" "}
                {selected === "trigger" ? "Trigger" : "Action"}
              </p>
              <button
                type="button"
                className="editor-delete-button"
                onClick={deleteSelectedNode}
              >
                {selected === "trigger" ? "Delete trigger" : "Delete action"}
              </button>
              {getConnectionsFor(selectedNode.service).length > 0 && (
                <label className="editor-field">
                  Connected account
                  <select
                    value={selectedConnection}
                    onChange={(event) =>
                      updateSelectedConnection(event.target.value)
                    }
                  >
                    {getConnectionsFor(selectedNode.service).map(
                      (connection) => (
                        <option key={connection.id} value={connection.id}>
                          {connection.external_account}
                        </option>
                      ),
                    )}
                  </select>
                </label>
              )}
              {selectedRequiresConnection &&
                getConnectionsFor(selectedNode.service).length === 0 && (
                  <div className="editor-connection-notice">
                    <strong>
                      {connections.some(
                        (connection) =>
                          connection.service === selectedNode.service,
                      )
                        ? "Reconnect this account"
                        : "Connect an account"}
                    </strong>
                    <p>
                      An active account is required to use this step. Connect
                      it, then refresh the account list.
                    </p>
                    {canConnectGoogle && (
                      <a
                        className="editor-connect-link"
                        href="/api/v1/oauth/google/start"
                        onClick={openGoogleOAuthPopup}
                      >
                        Connect Google account <span aria-hidden="true">↗</span>
                      </a>
                    )}
                    <button
                      type="button"
                      className="editor-refresh-connections"
                      onClick={() => void refreshConnections()}
                      disabled={refreshingConnections}
                    >
                      {refreshingConnections
                        ? "Refreshing…"
                        : "Refresh account list"}
                    </button>
                    {connectionError && (
                      <p className="editor-connection-error" role="alert">
                        {connectionError}
                      </p>
                    )}
                  </div>
                )}
              {selectedNode.params.map((parameter) => (
                <label className="editor-field" key={parameter.key}>
                  {localizedText(parameter.label, parameter.key)}
                  {parameter.required ? " *" : ""}
                  {parameter.options?.length ? (
                    <select
                      required={parameter.required}
                      value={String(selectedParams[parameter.key] ?? "")}
                      onChange={(event) =>
                        updateSelectedParam(parameter.key, event.target.value)
                      }
                    >
                      <option value="">Choose…</option>
                      {parameter.options.map((option) => (
                        <option key={option} value={option}>
                          {option}
                        </option>
                      ))}
                    </select>
                  ) : parameter.type === "boolean" ? (
                    <select
                      required={parameter.required}
                      value={
                        selectedParams[parameter.key] === undefined
                          ? ""
                          : String(selectedParams[parameter.key])
                      }
                      onChange={(event) =>
                        updateSelectedParam(
                          parameter.key,
                          event.target.value === "true",
                        )
                      }
                    >
                      <option value="">Choose…</option>
                      <option value="true">Yes</option>
                      <option value="false">No</option>
                    </select>
                  ) : (
                    <input
                      required={parameter.required}
                      type={parameter.type === "number" ? "number" : "text"}
                      value={String(selectedParams[parameter.key] ?? "")}
                      placeholder={parameter.required ? "Required" : "Optional"}
                      onChange={(event) =>
                        updateSelectedParam(
                          parameter.key,
                          parameter.type === "number" &&
                            event.target.value !== ""
                            ? Number(event.target.value)
                            : event.target.value,
                        )
                      }
                    />
                  )}
                </label>
              ))}
              {selected === condition?.id && (
                <p className="editor-note">
                  Condition branches are ready for actions. Add an action to
                  each path from the menu.
                </p>
              )}
              {!selectedNode.params.length && (
                <p className="editor-note">
                  No additional settings required for this step.
                </p>
              )}
            </div>
          ) : (
            <>
              <div className="editor-sidebar-heading">
                <div>
                  <p className="editor-eyebrow">BUILD YOUR FLOW</p>
                  <h2>Add a step</h2>
                </div>
                <span className="editor-sidebar-count">
                  {actions.length + reactions.length + 1}
                </span>
              </div>
              <div
                className="editor-tabs"
                role="tablist"
                aria-label="Workflow step types"
              >
                {(["action", "reaction", "condition"] as NodeKind[]).map(
                  (tab) => (
                    <button
                      type="button"
                      role="tab"
                      aria-selected={activeTab === tab}
                      className={activeTab === tab ? "is-active" : ""}
                      key={tab}
                      onClick={() => setActiveTab(tab)}
                    >
                      {tab === "action"
                        ? "Actions"
                        : tab === "reaction"
                          ? "Reactions"
                          : "Conditions"}
                    </button>
                  ),
                )}
              </div>
              <p className="editor-sidebar-help">
                Drag a step onto your flow, or click to add it.
              </p>
              {catalogueError && (
                <p className="editor-sidebar-error" role="alert">
                  {catalogueError}
                </p>
              )}
              <div className="editor-library">
                {activeTab === "action" &&
                  actions.map((item) => (
                    <button
                      type="button"
                      className="editor-library-item"
                      key={item.id}
                      draggable
                      onDragStart={(event) => {
                        event.dataTransfer.setData(
                          "application/arehaj-node-kind",
                          "action",
                        );
                        event.dataTransfer.setData(
                          "application/arehaj-node-id",
                          item.id,
                        );
                      }}
                      onClick={() => chooseAction(item)}
                    >
                      <span className="editor-library-icon trigger-icon">
                        ⚡
                      </span>
                      <span>
                        <strong>
                          {localizedText(item.description, item.id)}
                        </strong>
                        <small>{item.service}</small>
                      </span>
                      <span className="editor-library-plus">+</span>
                    </button>
                  ))}
                {activeTab === "reaction" &&
                  reactions.map((item) => (
                    <button
                      type="button"
                      className="editor-library-item"
                      key={item.id}
                      draggable
                      disabled={activeBranch === "main" && Boolean(condition)}
                      onDragStart={(event) => {
                        event.dataTransfer.setData(
                          "application/arehaj-node-kind",
                          "reaction",
                        );
                        event.dataTransfer.setData(
                          "application/arehaj-node-id",
                          item.id,
                        );
                      }}
                      onClick={() => addReaction(item)}
                    >
                      <span className="editor-library-icon reaction-icon">
                        ↗
                      </span>
                      <span>
                        <strong>
                          {localizedText(item.description, item.id)}
                        </strong>
                        <small>{item.service}</small>
                      </span>
                      <span className="editor-library-plus">+</span>
                    </button>
                  ))}
                {activeTab === "condition" && (
                  <button
                    type="button"
                    className="editor-library-item"
                    disabled={Boolean(condition)}
                    draggable={!condition}
                    onDragStart={(event) => {
                      event.dataTransfer.setData(
                        "application/arehaj-node-kind",
                        "condition",
                      );
                      event.dataTransfer.setData(
                        "application/arehaj-node-id",
                        "condition",
                      );
                    }}
                    onClick={addCondition}
                  >
                    <span className="editor-library-icon condition-icon">
                      ◇
                    </span>
                    <span>
                      <strong>If / else condition</strong>
                      <small>Split your flow into two paths</small>
                    </span>
                    <span className="editor-library-plus">+</span>
                  </button>
                )}
                {!catalogueError && services.length === 0 && (
                  <p className="editor-library-empty">
                    Loading available steps…
                  </p>
                )}
                {activeTab === "action" &&
                  !actions.length &&
                  services.length > 0 && (
                    <p className="editor-library-empty">
                      No triggers are available yet.
                    </p>
                  )}
                {activeTab === "reaction" &&
                  !reactions.length &&
                  services.length > 0 && (
                    <p className="editor-library-empty">
                      No actions are available yet.
                    </p>
                  )}
                {activeTab === "condition" && condition && (
                  <p className="editor-library-empty">
                    This flow already has a condition. Add actions to its
                    branches.
                  </p>
                )}
              </div>
              <div className="editor-sidebar-footer">
                <span className="editor-help-mark">?</span>
                <span>Need help getting started?</span>
                <button type="button" aria-label="Learn more">
                  ↗
                </button>
              </div>
            </>
          )}
        </aside>
      </main>
      {error && (
        <div className="editor-toast" role="alert">
          <span aria-hidden="true">!</span>
          {error}
          <button
            type="button"
            aria-label="Dismiss error"
            onClick={() => setError("")}
          >
            ×
          </button>
        </div>
      )}
    </div>
  );
}
