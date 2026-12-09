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
  getWorkflowCatalogue,
  getSession,
  listConnections,
  listWorkflows,
  login,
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
  createWorkflow: vi.fn(),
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

  it("redirects unknown routes to the login page", async () => {
    window.history.replaceState({}, "", "/does-not-exist");

    render(<Router />);

    expect(
      await screen.findByRole("button", { name: "Sign in" }),
    ).toBeInTheDocument();
    expect(window.location.pathname).toBe("/");
  });
});
