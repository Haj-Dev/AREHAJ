import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { listWorkflows } from "../lib/api";
import Dashboard from "./page";

vi.mock("../lib/api", () => ({
  listWorkflows: vi.fn(),
}));

describe("Dashboard", () => {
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
        created_at: "2026-01-01T00:00:00Z",
        updated_at: "2026-01-02T00:00:00Z",
      },
    ]);

    render(<Dashboard />);

    expect(
      await screen.findByRole("heading", { name: "Inbox triage" }),
    ).toBeInTheDocument();
    expect(screen.getByText("Active")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Add workflow" }),
    ).toBeInTheDocument();
  });

  it("shows an empty state when there are no workflows", async () => {
    vi.mocked(listWorkflows).mockResolvedValue([]);

    render(<Dashboard />);

    expect(await screen.findByText(/no workflows yet/i)).toBeInTheDocument();
  });
});
