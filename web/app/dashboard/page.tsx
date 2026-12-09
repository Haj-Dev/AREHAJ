import { useEffect, useState } from "react";
import { listWorkflows, type WorkflowSummary } from "../lib/api";

export default function Dashboard() {
  const [workflows, setWorkflows] = useState<WorkflowSummary[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");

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

  return (
    <div className="dashboard-root">
      <header className="dashboard-header">
        <a className="dashboard-brand" href="/dashboard">
          AREHAJ
        </a>
        <span className="dashboard-header-label">WORKSPACE</span>
      </header>

      <main className="dashboard-main">
        <section className="dashboard-content" aria-labelledby="dashboard-title">
          <p className="dashboard-eyebrow">YOUR AUTOMATIONS</p>
          <h1 className="dashboard-title" id="dashboard-title">
            Workflows
          </h1>
          <p className="dashboard-description">
            Manage the workflows you have created.
          </p>

          <div className="workflow-list" aria-live="polite">
            {loading && <p className="dashboard-message">Loading workflows…</p>}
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
                  <span
                    className={`workflow-status ${workflow.enabled ? "is-enabled" : ""}`}
                  >
                    {workflow.enabled ? "Active" : "Disabled"}
                  </span>
                </article>
              ))}
          </div>

          <button
            type="button"
            className="workflow-add-button"
            aria-label="Add workflow"
          >
            <span aria-hidden="true">+</span>
            <span>New workflow</span>
          </button>
        </section>
      </main>
    </div>
  );
}