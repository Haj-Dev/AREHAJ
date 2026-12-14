import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { getWorkflow, listWorkflowRuns } from "../lib/api";
import WorkflowHistory from "./page";

vi.mock("../lib/api", () => ({
  getWorkflow: vi.fn(),
  listWorkflowRuns: vi.fn(),
}));

describe("WorkflowHistory", () => {
  beforeEach(() => {
    vi.mocked(getWorkflow).mockResolvedValue({
      id: "workflow-1",
      name: "Inbox triage",
      enabled: true,
      version: 2,
      definition: {
        schema_version: 1,
        trigger: { action: "gmail.email_received", params: {} },
        body: { steps: [] },
      },
    });
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it("shows recent runs and their outcomes", async () => {
    vi.mocked(listWorkflowRuns).mockResolvedValue([
      {
        id: "run-success-1",
        status: "succeeded",
        error_code: null,
        created_at: "2026-03-01T10:00:00Z",
        started_at: "2026-03-01T10:00:01Z",
        finished_at: "2026-03-01T10:00:02Z",
      },
      {
        id: "run-failed-2",
        status: "failed",
        error_code: "step_failed",
        created_at: "2026-03-01T09:00:00Z",
        started_at: "2026-03-01T09:00:01Z",
        finished_at: "2026-03-01T09:00:02Z",
      },
      {
        id: "run-no-action-3",
        status: "no_action",
        error_code: null,
        created_at: "2026-03-01T08:00:00Z",
        started_at: "2026-03-01T08:00:01Z",
        finished_at: "2026-03-01T08:00:02Z",
      },
    ]);

    render(<WorkflowHistory workflowId="workflow-1" />);

    expect(
      await screen.findByRole("heading", { name: "Inbox triage" }),
    ).toBeInTheDocument();
    expect(screen.getByText("Success")).toBeInTheDocument();
    expect(screen.getByText("Failed")).toBeInTheDocument();
    expect(screen.getByText("No action")).toBeInTheDocument();
    expect(screen.getByText("step_failed")).toBeInTheDocument();
  });

  it("shows an empty state when the workflow has no runs", async () => {
    vi.mocked(listWorkflowRuns).mockResolvedValue([]);

    render(<WorkflowHistory workflowId="workflow-1" />);

    expect(await screen.findByText(/no runs yet/i)).toBeInTheDocument();
  });
});
