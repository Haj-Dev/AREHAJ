import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { listWorkflows, login } from "./lib/api";
import Router from "./Router";

vi.mock("./lib/api", () => ({
  listWorkflows: vi.fn(),
  login: vi.fn(),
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
    expect(listWorkflows).toHaveBeenCalledOnce();
  });
});
