import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  ApiError,
  createWorkflow,
  deleteWorkflow,
  getWorkflow,
  getWorkflowCatalogue,
  getSession,
  listConnections,
  listWorkflowRuns,
  listWorkflows,
  login,
  updateWorkflow,
} from "./lib/api";
import Router from "./Router";

vi.mock("./lib/api", () => ({
  ApiError: class ApiError extends Error {
    constructor(
      public status: number,
      message: string,
    ) {
      super(message);
    }
  },
  getSession: vi.fn(),
  listWorkflows: vi.fn(),
  login: vi.fn(),
  getWorkflowCatalogue: vi.fn(),
  listConnections: vi.fn(),
  listWorkflowRuns: vi.fn(),
  createWorkflow: vi.fn(),
  getWorkflow: vi.fn(),
  updateWorkflow: vi.fn(),
  deleteWorkflow: vi.fn(),
}));

describe("Router", () => {
  afterEach(() => {
    cleanup();
    window.history.replaceState({}, "", "/");
    vi.clearAllMocks();
  });

  it("opens the dashboard after a successful login", async () => {
    vi.mocked(login).mockResolvedValue(new Response());
    vi.mocked(getSession).mockResolvedValue(
      new Response(null, { status: 204 }),
    );
    vi.mocked(listWorkflows).mockResolvedValue([]);
    vi.mocked(getWorkflowCatalogue).mockResolvedValue([]);
    vi.mocked(listConnections).mockResolvedValue([]);
    window.history.replaceState({}, "", "/");

    render(<Router />);
    fireEvent.change(screen.getByLabelText("Email"), {
      target: { value: "ada@example.com" },
    });
    fireEvent.change(screen.getByLabelText("Password"), {
      target: { value: "correct-horse-battery-staple" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Sign in" }));

    expect(
      await screen.findByRole("heading", { name: "Workflows" }),
    ).toBeInTheDocument();
    await waitFor(() => expect(listWorkflows).toHaveBeenCalledOnce());
  });

  it("opens the workflow editor from the dashboard create button", async () => {
    vi.mocked(getSession).mockResolvedValue(
      new Response(null, { status: 204 }),
    );
    vi.mocked(listWorkflows).mockResolvedValue([]);
    vi.mocked(getWorkflowCatalogue).mockResolvedValue([]);
    vi.mocked(listConnections).mockResolvedValue([]);
    window.history.replaceState({}, "", "/dashboard");

    render(<Router />);
    fireEvent.click(
      await screen.findByRole("button", { name: "Add workflow" }),
    );

    expect(
      await screen.findByRole("heading", { name: "Add a step" }),
    ).toBeInTheDocument();
  });

  it("redirects a protected route to login when the session is unauthorized", async () => {
    vi.mocked(getSession).mockRejectedValue(new ApiError(401, "Unauthorized"));
    window.history.replaceState({}, "", "/dashboard");

    render(<Router />);

    expect(
      await screen.findByRole("button", { name: "Sign in" }),
    ).toBeInTheDocument();
    expect(window.location.pathname).toBe("/");
  });

  it("protects direct workflow edit URLs with the session check", async () => {
    vi.mocked(getSession).mockRejectedValue(new ApiError(401, "Unauthorized"));
    window.history.replaceState({}, "", "/edit/workflow-42");

    render(<Router />);

    expect(
      await screen.findByRole("button", { name: "Sign in" }),
    ).toBeInTheDocument();
    expect(getSession).toHaveBeenCalledOnce();
    expect(window.location.pathname).toBe("/");
    expect(screen.queryByRole("button", { name: "Save changes" })).toBeNull();
  });

  it("loads run history from a protected workflow history URL", async () => {
    vi.mocked(getSession).mockResolvedValue(
      new Response(null, { status: 204 }),
    );
    vi.mocked(getWorkflow).mockResolvedValue({
      id: "workflow-42",
      name: "Inbox triage",
      enabled: true,
      version: 1,
      definition: {
        schema_version: 1,
        trigger: { action: "mail.received", params: {} },
        body: { steps: [] },
      },
    });
    vi.mocked(listWorkflowRuns).mockResolvedValue([]);
    window.history.replaceState({}, "", "/history/workflow-42");

    render(<Router />);

    expect(
      await screen.findByRole("heading", { name: "Inbox triage" }),
    ).toBeInTheDocument();
    expect(listWorkflowRuns).toHaveBeenCalledWith("workflow-42");
  });

  it("redirects unknown routes to the login page", async () => {
    window.history.replaceState({}, "", "/does-not-exist");

    render(<Router />);

    expect(
      await screen.findByRole("button", { name: "Sign in" }),
    ).toBeInTheDocument();
    expect(window.location.pathname).toBe("/");
  });

  it("opens the selected workflow in edit mode from the dashboard", async () => {
    vi.mocked(getSession).mockResolvedValue(
      new Response(null, { status: 204 }),
    );
    vi.mocked(listWorkflows).mockResolvedValue([
      {
        id: "workflow-42",
        name: "Existing workflow",
        enabled: false,
        version: 1,
        trigger_action: "mail.received",
        created_at: "2026-01-01T00:00:00Z",
        updated_at: "2026-01-02T00:00:00Z",
      },
    ]);
    vi.mocked(getWorkflowCatalogue).mockResolvedValue([
      {
        id: "mail",
        name: { en: "Mail" },
        auth: { kind: "none" },
        actions: [
          {
            id: "mail.received",
            service: "mail",
            description: { en: "New email" },
            params: [],
          },
        ],
        reactions: [],
      },
    ]);
    vi.mocked(listConnections).mockResolvedValue([]);
    vi.mocked(getWorkflow).mockResolvedValue({
      id: "workflow-42",
      name: "Existing workflow",
      enabled: false,
      version: 1,
      definition: {
        schema_version: 1,
        trigger: { action: "mail.received", params: {} },
        body: { steps: [] },
      },
    });
    window.history.replaceState({}, "", "/dashboard");

    render(<Router />);
    fireEvent.click(
      await screen.findByRole("button", { name: "Edit Existing workflow" }),
    );

    expect(
      await screen.findByRole("button", { name: "Save changes" }),
    ).toBeInTheDocument();
    expect(getWorkflow).toHaveBeenCalledWith("workflow-42");
    expect(createWorkflow).not.toHaveBeenCalled();
    expect(updateWorkflow).not.toHaveBeenCalled();
    expect(deleteWorkflow).not.toHaveBeenCalled();
  });
});
