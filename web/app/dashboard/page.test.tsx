import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  deleteWorkflow,
  getWorkflowCatalogue,
  listConnections,
  listWorkflows,
  setWorkflowEnabled,
} from "../lib/api";
import Dashboard from "./page";

vi.mock("../lib/api", () => ({
  getWorkflowCatalogue: vi.fn(),
  deleteWorkflow: vi.fn(),
  listConnections: vi.fn(),
  listWorkflows: vi.fn(),
  setWorkflowEnabled: vi.fn(),
}));

describe("Dashboard", () => {
  beforeEach(() => {
    vi.mocked(getWorkflowCatalogue).mockResolvedValue([]);
    vi.mocked(listConnections).mockResolvedValue([]);
    vi.mocked(deleteWorkflow).mockResolvedValue();
    vi.mocked(setWorkflowEnabled).mockResolvedValue();
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it("shows the workflows returned by the API", async () => {
    vi.mocked(listWorkflows).mockResolvedValue([
      {
        id: "workflow-1",
        name: "Inbox triage",
        enabled: true,
        version: 2,
        trigger_action: "gmail.email_received",
        latest_run_status: "succeeded",
        created_at: "2026-01-01T00:00:00Z",
        updated_at: "2026-01-02T00:00:00Z",
      },
    ]);

    render(<Dashboard />);

    expect(
      await screen.findByRole("heading", { name: "Inbox triage" }),
    ).toBeInTheDocument();
    expect(screen.getByText("WORKSPACE · dev")).toBeInTheDocument();
    expect(screen.getByText("Active")).toBeInTheDocument();
    expect(screen.getByText("Success")).toBeInTheDocument();
    expect(
      screen.getByRole("link", { name: "View history for Inbox triage" }),
    ).toHaveAttribute("href", "/history/workflow-1");
    expect(
      screen.getByRole("button", { name: "Add workflow" }),
    ).toBeInTheDocument();
  });

  it("shows failed and no-action outcomes for the latest run", async () => {
    vi.mocked(listWorkflows).mockResolvedValue([
      {
        id: "workflow-2",
        name: "Failed workflow",
        enabled: true,
        version: 1,
        trigger_action: null,
        latest_run_status: "failed",
        created_at: "2026-01-01T00:00:00Z",
        updated_at: "2026-01-02T00:00:00Z",
      },
      {
        id: "workflow-3",
        name: "Quiet workflow",
        enabled: true,
        version: 1,
        trigger_action: null,
        latest_run_status: "no_action",
        created_at: "2026-01-01T00:00:00Z",
        updated_at: "2026-01-02T00:00:00Z",
      },
    ]);

    render(<Dashboard />);

    expect(await screen.findByText("Failed")).toBeInTheDocument();
    expect(screen.getByText("No action")).toBeInTheDocument();
  });

  it("shows an empty state when there are no workflows", async () => {
    vi.mocked(listWorkflows).mockResolvedValue([]);

    render(<Dashboard />);

    expect(await screen.findByText(/no workflows yet/i)).toBeInTheDocument();
  });

  it("offers an editor button and requires confirmation before deleting a workflow", async () => {
    vi.mocked(listWorkflows).mockResolvedValue([
      {
        id: "workflow-1",
        name: "Inbox triage",
        enabled: false,
        version: 1,
        trigger_action: null,
        created_at: "2026-01-01T00:00:00Z",
        updated_at: "2026-01-02T00:00:00Z",
      },
    ]);
    const onEditWorkflow = vi.fn();

    render(<Dashboard onEditWorkflow={onEditWorkflow} />);

    await screen.findByRole("heading", { name: "Inbox triage" });
    fireEvent.click(screen.getByRole("button", { name: "Edit Inbox triage" }));
    expect(onEditWorkflow).toHaveBeenCalledWith("workflow-1");

    fireEvent.click(
      screen.getByRole("button", { name: "Delete Inbox triage" }),
    );
    expect(screen.getByText("Delete this workflow?")).toBeInTheDocument();
    expect(deleteWorkflow).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Confirm delete" }));
    await waitFor(() =>
      expect(deleteWorkflow).toHaveBeenCalledWith("workflow-1"),
    );
    expect(
      screen.queryByRole("heading", { name: "Inbox triage" }),
    ).not.toBeInTheDocument();
  });

  it("updates a workflow's enabled state after the API succeeds", async () => {
    vi.mocked(listWorkflows).mockResolvedValue([
      {
        id: "workflow-1",
        name: "Inbox triage",
        enabled: true,
        version: 2,
        trigger_action: "gmail.email_received",
        created_at: "2026-01-01T00:00:00Z",
        updated_at: "2026-01-02T00:00:00Z",
      },
    ]);

    render(<Dashboard />);

    fireEvent.click(
      await screen.findByRole("button", { name: "Toggle Inbox triage" }),
    );

    await waitFor(() => {
      expect(setWorkflowEnabled).toHaveBeenCalledWith("workflow-1", false);
      expect(screen.getByText("Disabled")).toBeInTheDocument();
    });
  });

  it("keeps the current state and shows an error when an update fails", async () => {
    vi.mocked(listWorkflows).mockResolvedValue([
      {
        id: "workflow-1",
        name: "Inbox triage",
        enabled: true,
        version: 2,
        trigger_action: "gmail.email_received",
        created_at: "2026-01-01T00:00:00Z",
        updated_at: "2026-01-02T00:00:00Z",
      },
    ]);
    vi.mocked(setWorkflowEnabled).mockRejectedValue(
      new Error("Request failed"),
    );

    render(<Dashboard />);

    fireEvent.click(
      await screen.findByRole("button", { name: "Toggle Inbox triage" }),
    );

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Request failed",
    );
    expect(screen.getByText("Active")).toBeInTheDocument();
  });

  it("shows connected services and lets the user connect another Google account", async () => {
    vi.mocked(getWorkflowCatalogue).mockResolvedValue([
      {
        id: "gmail",
        name: { en: "Gmail" },
        auth: {
          kind: "oauth2",
          provider: "google",
          scopes: ["gmail.readonly"],
        },
        actions: [],
        reactions: [],
      },
    ]);
    vi.mocked(listConnections).mockResolvedValue([
      {
        id: "connection-1",
        service: "gmail",
        external_account: "ada@example.com",
        status: "active",
      },
    ]);

    render(<Dashboard />);

    expect(await screen.findByText("ada@example.com")).toBeInTheDocument();
    expect(screen.getByText("1 connected")).toBeInTheDocument();
    expect(
      screen.getByRole("link", { name: "Connect another Google account" }),
    ).toHaveAttribute("href", "/api/v1/oauth/google/start");
  });

  it("offers a Google OAuth connection when no account is connected", async () => {
    vi.mocked(getWorkflowCatalogue).mockResolvedValue([
      {
        id: "gmail",
        name: { en: "Gmail" },
        auth: {
          kind: "oauth2",
          provider: "google",
          scopes: ["gmail.readonly"],
        },
        actions: [],
        reactions: [],
      },
    ]);

    render(<Dashboard />);

    expect(
      await screen.findByRole("link", { name: "Connect Google" }),
    ).toHaveAttribute("href", "/api/v1/oauth/google/start");
  });
});
