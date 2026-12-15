import { useEffect, useState } from "react";
import { getWorkflow, listWorkflowRuns, type WorkflowRun } from "../lib/api";

function statusLabel(status: WorkflowRun["status"]) {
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
  }
}

function statusClass(status: WorkflowRun["status"]) {
  if (status === "succeeded") return "is-success";
  if (status === "failed") return "is-failed";
  if (status === "no_action") return "is-no-action";
  return "is-pending";
}

function formatDate(value: string | null) {
  if (!value) return "-";
  return new Intl.DateTimeFormat(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  }).format(new Date(value));
}

export default function WorkflowHistory({
  workflowId,
  onBack,
}: {
  workflowId: string;
  onBack?: () => void;
}) {
  const [workflowName, setWorkflowName] = useState("");
  const [runs, setRuns] = useState<WorkflowRun[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");

  useEffect(() => {
    let active = true;

    Promise.all([getWorkflow(workflowId), listWorkflowRuns(workflowId)])
      .then(([workflow, history]) => {
        if (!active) return;
        setWorkflowName(workflow.name);
        setRuns(history);
      })
      .catch((reason: unknown) => {
        console.error(reason);
        if (active) {
          setError(
            reason instanceof Error && reason.message
              ? reason.message
              : "Couldn't load this workflow's run history. Please try again.",
          );
        }
      })
      .finally(() => {
        if (active) setLoading(false);
      });

    return () => {
      active = false;
    };
  }, [workflowId]);

  return (
    <div className="dashboard-root">
      <header className="dashboard-header">
        <a
          className="dashboard-brand"
          href="/dashboard"
          onClick={(event) => {
            if (onBack) {
              event.preventDefault();
              onBack();
            }
          }}
        >
          AREHAJ
        </a>
        <span className="dashboard-header-label">WORKSPACE</span>
      </header>

      <main className="dashboard-main">
        <section className="dashboard-content" aria-labelledby="history-title">
          <a
            className="history-back-link"
            href="/dashboard"
            onClick={(event) => {
              if (onBack) {
                event.preventDefault();
                onBack();
              }
            }}
          >
            <span aria-hidden="true">←</span> Workflows
          </a>
          <p className="dashboard-eyebrow">RUN HISTORY</p>
          <h1 className="dashboard-title" id="history-title">
            {workflowName || "Workflow history"}
          </h1>
          <p className="dashboard-description">
            Recent activity for this workflow.
          </p>

          <section className="run-history-section" aria-label="Workflow runs">
            {loading && (
              <p className="dashboard-message">Loading run history…</p>
            )}
            {!loading && error && (
              <p className="dashboard-message dashboard-error" role="alert">
                {error}
              </p>
            )}
            {!loading && !error && runs.length === 0 && (
              <p className="dashboard-message">
                No runs yet. Run details will appear here when this workflow
                processes an event.
              </p>
            )}
            {!loading && !error && runs.length > 0 && (
              <div className="run-history-table-wrap">
                <table className="run-history-table">
                  <thead>
                    <tr>
                      <th scope="col">Run</th>
                      <th scope="col">Status</th>
                      <th scope="col">Started</th>
                      <th scope="col">Finished</th>
                      <th scope="col">Details</th>
                    </tr>
                  </thead>
                  <tbody>
                    {runs.map((run) => (
                      <tr key={run.id}>
                        <td className="run-id">{run.id.slice(0, 8)}</td>
                        <td>
                          <span
                            className={`workflow-run-status ${statusClass(run.status)}`}
                          >
                            {statusLabel(run.status)}
                          </span>
                        </td>
                        <td>{formatDate(run.started_at ?? run.created_at)}</td>
                        <td>{formatDate(run.finished_at)}</td>
                        <td>{run.error_code ?? "-"}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
            {!loading && !error && runs.length > 0 && (
              <p className="run-history-footnote">
                Showing the latest 100 runs.
              </p>
            )}
          </section>
        </section>
      </main>
    </div>
  );
}
