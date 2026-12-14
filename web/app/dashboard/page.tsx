import { useCallback, useEffect, useState } from "react";
import {
  deleteWorkflow,
  getWorkflowCatalogue,
  listConnections,
  listWorkflows,
  setWorkflowEnabled,
  type WorkflowConnection,
  type WorkflowService,
  type WorkflowSummary,
} from "../lib/api";
import { openGoogleOAuthPopup } from "../lib/oauth";

const releaseTag = import.meta.env.VITE_RELEASE_TAG ?? "dev";

function displayName(values: Record<string, string>, fallback: string) {
  return values.en ?? values.fr ?? Object.values(values)[0] ?? fallback;
}

function providerName(provider: string) {
  if (provider === "google") return "Google";
  return provider.charAt(0).toUpperCase() + provider.slice(1);
}

function runStatusLabel(status: string | null | undefined) {
  switch (status) {
    case "succeeded":
      return "Success";
    case "failed":
      return "Failed";
    case "no_action":
      return "No action";
    case "running":
      return "Running";
    case "queued":
      return "Queued";
    default:
      return "No runs";
  }
}

function runStatusClass(status: string | null | undefined) {
  if (status === "succeeded") return "is-success";
  if (status === "failed") return "is-failed";
  if (status === "no_action") return "is-no-action";
  if (status === "running" || status === "queued") return "is-pending";
  return "is-empty";
}

export default function Dashboard({
  onCreateWorkflow,
  onEditWorkflow,
  onHistoryWorkflow,
}: {
  onCreateWorkflow?: () => void;
  onEditWorkflow?: (workflowId: string) => void;
  onHistoryWorkflow?: (workflowId: string) => void;
}) {
  const [workflows, setWorkflows] = useState<WorkflowSummary[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [services, setServices] = useState<WorkflowService[]>([]);
  const [connections, setConnections] = useState<WorkflowConnection[]>([]);
  const [servicesLoading, setServicesLoading] = useState(true);
  const [connectionsLoading, setConnectionsLoading] = useState(true);
  const [servicesError, setServicesError] = useState("");
  const [connectionsError, setConnectionsError] = useState("");
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [deletingWorkflowId, setDeletingWorkflowId] = useState<string | null>(
    null,
  );
  const [workflowActionError, setWorkflowActionError] = useState("");
  const [updatingWorkflows, setUpdatingWorkflows] = useState<Set<string>>(
    () => new Set(),
  );

  const refreshConnections = useCallback(async () => {
    setConnectionsLoading(true);
    setConnectionsError("");
    try {
      setConnections(await listConnections());
    } catch (reason: unknown) {
      console.error(reason);
      setConnectionsError(
        reason instanceof Error && reason.message
          ? reason.message
          : "Couldn't load your connected services. Please try again.",
      );
    } finally {
      setConnectionsLoading(false);
    }
  }, []);

  useEffect(() => {
    let active = true;

    async function loadWorkflows() {
      try {
        const result = await listWorkflows();
        if (active) setWorkflows(result);
      } catch (reason: unknown) {
        console.error(reason);
        if (active) {
          setError(
            reason instanceof Error && reason.message
              ? reason.message
              : "Couldn't load your workflows. Please try again.",
          );
        }
      } finally {
        if (active) setLoading(false);
      }
    }

    void loadWorkflows();
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    let active = true;

    async function loadServices() {
      try {
        const result = await getWorkflowCatalogue();
        if (active)
          setServices(result.filter((service) => service.auth.kind !== "none"));
      } catch (reason: unknown) {
        console.error(reason);
        if (active) {
          setServicesError(
            reason instanceof Error && reason.message
              ? reason.message
              : "Couldn't load available services. Please try again.",
          );
        }
      } finally {
        if (active) setServicesLoading(false);
      }
    }

    async function loadConnections() {
      try {
        const result = await listConnections();
        if (active) setConnections(result);
      } catch (reason: unknown) {
        console.error(reason);
        if (active) {
          setConnectionsError(
            reason instanceof Error && reason.message
              ? reason.message
              : "Couldn't load your connected services. Please try again.",
          );
        }
      } finally {
        if (active) setConnectionsLoading(false);
      }
    }

    void loadServices();
    void loadConnections();
    const handleFocus = () => void refreshConnections();
    window.addEventListener("focus", handleFocus);
    return () => {
      active = false;
      window.removeEventListener("focus", handleFocus);
    };
  }, [refreshConnections]);

  function connectionsFor(serviceId: string) {
    return connections.filter((connection) => connection.service === serviceId);
  }

  async function toggleWorkflow(workflow: WorkflowSummary) {
    const enabled = !workflow.enabled;
    setWorkflowActionError("");
    setUpdatingWorkflows((current) => new Set(current).add(workflow.id));
    try {
      await setWorkflowEnabled(workflow.id, enabled);
      setWorkflows((current) =>
        current.map((item) =>
          item.id === workflow.id ? { ...item, enabled } : item,
        ),
      );
    } catch (reason: unknown) {
      console.error(reason);
      setWorkflowActionError(
        reason instanceof Error && reason.message
          ? reason.message
          : `Couldn't ${enabled ? "enable" : "disable"} "${workflow.name}". Please try again.`,
      );
    } finally {
      setUpdatingWorkflows((current) => {
        const next = new Set(current);
        next.delete(workflow.id);
        return next;
      });
    }
  }

  async function removeWorkflow(workflow: WorkflowSummary) {
    setWorkflowActionError("");
    setDeletingWorkflowId(workflow.id);
    try {
      await deleteWorkflow(workflow.id);
      setWorkflows((current) =>
        current.filter((item) => item.id !== workflow.id),
      );
      setConfirmDeleteId(null);
    } catch (reason: unknown) {
      console.error(reason);
      setWorkflowActionError(
        reason instanceof Error && reason.message
          ? reason.message
          : `Couldn't delete "${workflow.name}". Please try again.`,
      );
    } finally {
      setDeletingWorkflowId(null);
    }
  }

  return (
    <div className="dashboard-root">
      <header className="dashboard-header">
        <a className="dashboard-brand" href="/dashboard">
          AREHAJ
        </a>
        <span className="dashboard-header-label">WORKSPACE · {releaseTag}</span>
      </header>

      <main className="dashboard-main">
        <section
          className="dashboard-content"
          aria-labelledby="dashboard-title"
        >
          <p className="dashboard-eyebrow">YOUR AUTOMATIONS</p>
          <h1 className="dashboard-title" id="dashboard-title">
            Workflows
          </h1>
          <p className="dashboard-description">
            Manage the workflows you have created.
          </p>

          <section
            className="service-section"
            aria-labelledby="service-section-title"
          >
            <div className="service-section-heading">
              <div>
                <p className="dashboard-eyebrow">YOUR ACCOUNTS</p>
                <h2 id="service-section-title">Connected services</h2>
                <p>
                  Connect an account to use its triggers and actions in your
                  workflows.
                </p>
              </div>
              <button
                type="button"
                className="service-refresh-button"
                onClick={() => void refreshConnections()}
                disabled={connectionsLoading}
              >
                {connectionsLoading ? "Refreshing…" : "Refresh"}
              </button>
            </div>

            {servicesLoading && (
              <p className="dashboard-message">Loading available services…</p>
            )}
            {!servicesLoading && servicesError && (
              <p className="dashboard-message dashboard-error" role="alert">
                {servicesError}
              </p>
            )}
            {connectionsError && (
              <p className="dashboard-message dashboard-error" role="alert">
                {connectionsError}
              </p>
            )}
            {!servicesLoading && !servicesError && services.length === 0 && (
              <p className="dashboard-message">
                No services need an account connection yet.
              </p>
            )}
            {!servicesLoading && !servicesError && services.length > 0 && (
              <div className="service-grid">
                {services.map((service) => {
                  const serviceConnections = connectionsFor(service.id);
                  const activeConnections = serviceConnections.filter(
                    (connection) => connection.status === "active",
                  );
                  const oauthProvider =
                    service.auth.kind === "oauth2"
                      ? service.auth.provider
                      : null;
                  const provider = oauthProvider
                    ? providerName(oauthProvider)
                    : "account";
                  const oauthStart =
                    oauthProvider === "google"
                      ? "/api/v1/oauth/google/start"
                      : null;

                  return (
                    <article className="service-card" key={service.id}>
                      <div className="service-card-top">
                        <div className="service-identity">
                          <span className="service-icon" aria-hidden="true">
                            {displayName(service.name, service.id)
                              .slice(0, 1)
                              .toUpperCase()}
                          </span>
                          <div>
                            <h3>{displayName(service.name, service.id)}</h3>
                            <p>{service.id}</p>
                          </div>
                        </div>
                        <span
                          className={`service-state ${activeConnections.length ? "is-connected" : ""}`}
                        >
                          {activeConnections.length
                            ? `${activeConnections.length} connected`
                            : serviceConnections.length
                              ? "Reconnect needed"
                              : "Not connected"}
                        </span>
                      </div>

                      {activeConnections.length > 0 ? (
                        <ul className="service-account-list">
                          {activeConnections.map((connection) => (
                            <li key={connection.id}>
                              <span
                                className="service-account-check"
                                aria-hidden="true"
                              >
                                ✓
                              </span>
                              <span>{connection.external_account}</span>
                            </li>
                          ))}
                        </ul>
                      ) : (
                        <p className="service-connect-description">
                          {serviceConnections.length
                            ? "Your saved connection needs attention before workflows can use it."
                            : `Authorize ${provider} to use this service in your workflows.`}
                        </p>
                      )}

                      {oauthStart ? (
                        <a
                          className={`service-connect-button ${activeConnections.length ? "is-secondary" : ""}`}
                          href={oauthStart}
                          onClick={openGoogleOAuthPopup}
                        >
                          {activeConnections.length
                            ? `Connect another ${provider} account`
                            : serviceConnections.length
                              ? `Reconnect ${provider}`
                              : `Connect ${provider}`}
                          <span aria-hidden="true">↗</span>
                        </a>
                      ) : (
                        <p className="service-connect-unavailable">
                          Connection setup for this service is not available
                          yet.
                        </p>
                      )}
                    </article>
                  );
                })}
              </div>
            )}
          </section>

          <section
            className="workflow-section"
            aria-labelledby="workflow-section-title"
          >
            <div className="workflow-section-heading">
              <h2 id="workflow-section-title">Your workflows</h2>
              <span>{workflows.length}</span>
            </div>
            {workflowActionError && (
              <p className="dashboard-message dashboard-error" role="alert">
                {workflowActionError}
              </p>
            )}
            <div className="workflow-list" aria-live="polite">
              {loading && (
                <p className="dashboard-message">Loading workflows…</p>
              )}
              {!loading && error && (
                <p className="dashboard-message dashboard-error" role="alert">
                  {error}
                </p>
              )}
              {!loading && !error && workflows.length === 0 && (
                <p className="dashboard-message">
                  No workflows yet. Add one to get started.
                </p>
              )}
              {!loading &&
                !error &&
                workflows.map((workflow) => (
                  <article className="workflow-card" key={workflow.id}>
                    <div className="workflow-card-copy">
                      <h2>{workflow.name}</h2>
                      <p>Version {workflow.version}</p>
                    </div>
                    <div className="workflow-run-summary">
                      <span className="workflow-run-label">Latest run</span>
                      <span
                        className={`workflow-run-status ${runStatusClass(workflow.latest_run_status)}`}
                      >
                        {runStatusLabel(workflow.latest_run_status)}
                      </span>
                      <a
                        className="workflow-history-link"
                        href={`/history/${encodeURIComponent(workflow.id)}`}
                        aria-label={`View history for ${workflow.name}`}
                        onClick={(event) => {
                          if (onHistoryWorkflow) {
                            event.preventDefault();
                            onHistoryWorkflow(workflow.id);
                          }
                        }}
                      >
                        History
                      </a>
                    </div>
                    <span
                      className={`workflow-status ${workflow.enabled ? "is-enabled" : ""}`}
                    >
                      {workflow.enabled ? "Active" : "Disabled"}
                    </span>
                    <div className="workflow-card-actions">
                      {confirmDeleteId === workflow.id ? (
                        <>
                          <span className="workflow-delete-prompt">
                            Delete this workflow?
                          </span>
                          <button
                            type="button"
                            className="workflow-delete-confirm"
                            onClick={() => void removeWorkflow(workflow)}
                            disabled={deletingWorkflowId === workflow.id}
                          >
                            {deletingWorkflowId === workflow.id
                              ? "Deleting…"
                              : "Confirm delete"}
                          </button>
                          <button
                            type="button"
                            className="workflow-action-cancel"
                            onClick={() => setConfirmDeleteId(null)}
                            disabled={deletingWorkflowId === workflow.id}
                          >
                            Cancel
                          </button>
                        </>
                      ) : (
                        <>
                          <button
                            type="button"
                            className="workflow-toggle"
                            aria-label={`Toggle ${workflow.name}`}
                            aria-pressed={workflow.enabled}
                            disabled={updatingWorkflows.has(workflow.id)}
                            onClick={() => void toggleWorkflow(workflow)}
                          >
                            {updatingWorkflows.has(workflow.id)
                              ? "Updating…"
                              : workflow.enabled
                                ? "Disable"
                                : "Enable"}
                          </button>
                          <button
                            type="button"
                            className="workflow-edit-button"
                            aria-label={`Edit ${workflow.name}`}
                            onClick={() =>
                              onEditWorkflow
                                ? onEditWorkflow(workflow.id)
                                : window.location.assign(
                                    `/edit/${encodeURIComponent(workflow.id)}`,
                                  )
                            }
                          >
                            Edit
                          </button>
                          <button
                            type="button"
                            className="workflow-delete-button"
                            aria-label={`Delete ${workflow.name}`}
                            onClick={() => setConfirmDeleteId(workflow.id)}
                          >
                            Delete
                          </button>
                        </>
                      )}
                    </div>
                  </article>
                ))}
            </div>

            <button
              type="button"
              className="workflow-add-button"
              aria-label="Add workflow"
              onClick={onCreateWorkflow}
            >
              <span aria-hidden="true">+</span>
              <span>New workflow</span>
            </button>
          </section>
        </section>
      </main>
    </div>
  );
}
