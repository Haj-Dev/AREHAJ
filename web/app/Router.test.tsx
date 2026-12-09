import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  getWorkflowCatalogue,
  listConnections,
  listWorkflows,
  login,
} from "./lib/api";
import Router from "./Router";

vi.mock("./lib/api", () => ({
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
});
