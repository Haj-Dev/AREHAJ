import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { login } from "../lib/api";
import Login from "./page";

vi.mock("../lib/api", () => ({
  login: vi.fn(),
}));

describe("Login", () => {
  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it("submits valid credentials and shows success", async () => {
    vi.mocked(login).mockResolvedValue(new Response());
    render(<Login />);

    fireEvent.change(screen.getByLabelText("Email"), {
      target: { value: "ada@example.com" },
    });
    fireEvent.change(screen.getByLabelText("Password"), {
      target: { value: "correct-horse-battery-staple" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Sign in" }));

    expect(await screen.findByRole("status")).toHaveTextContent(
      "Signed in successfully.",
    );
    expect(login).toHaveBeenCalledWith(
      "ada@example.com",
      "correct-horse-battery-staple",
    );
  });

  it("shows an API error when sign-in fails", async () => {
    vi.mocked(login).mockRejectedValue(new Error("Invalid credentials"));
    vi.spyOn(console, "error").mockImplementation(() => {});
    render(<Login />);

    fireEvent.change(screen.getByLabelText("Email"), {
      target: { value: "ada@example.com" },
    });
    fireEvent.change(screen.getByLabelText("Password"), {
      target: { value: "wrong-password" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Sign in" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Invalid credentials",
    );
  });
});
