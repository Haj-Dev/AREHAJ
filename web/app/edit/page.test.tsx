import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import EditWorkflow from "./page";
import {
  createWorkflow,
  getWorkflow,
  getWorkflowCatalogue,
  listConnections,
  updateWorkflow,
} from "../lib/api";

vi.mock("../lib/api", () => ({
  createWorkflow: vi.fn(),
  getWorkflow: vi.fn(),
  getWorkflowCatalogue: vi.fn(),
  listConnections: vi.fn(),
  updateWorkflow: vi.fn(),
}));

describe("EditWorkflow", () => {
  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it("builds and saves a workflow from the available trigger and action blocks", async () => {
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
            outputs: [
              { key: "subject", type: "string", label: { en: "Subject" } },
            ],
          },
        ],
        reactions: [
          {
            id: "mail.reply",
            service: "mail",
            description: { en: "Send a reply" },
            params: [],
            outputs: [],
          },
        ],
      },
    ]);
    vi.mocked(listConnections).mockResolvedValue([]);
    vi.mocked(createWorkflow).mockResolvedValue();

    render(<EditWorkflow onBack={vi.fn()} />);

    fireEvent.change(screen.getByRole("textbox", { name: "Workflow name" }), {
      target: { value: "Reply to email" },
    });
    fireEvent.click(await screen.findByRole("button", { name: /New email/ }));
    fireEvent.click(screen.getByRole("button", { name: "Close settings" }));
    fireEvent.click(screen.getByRole("tab", { name: "Reactions" }));
    fireEvent.click(screen.getByRole("button", { name: /Send a reply/ }));
    fireEvent.click(screen.getByRole("button", { name: "Close settings" }));
    fireEvent.click(screen.getByRole("button", { name: "Save workflow" }));

    await waitFor(() => expect(createWorkflow).toHaveBeenCalledOnce());
    expect(createWorkflow).toHaveBeenCalledWith(
      "Reply to email",
      expect.objectContaining({
        schema_version: 1,
        trigger: { action: "mail.received", params: {} },
        body: {
          steps: [{ id: "node_1", reaction: "mail.reply", params: {} }],
        },
      }),
    );
  });

  it("explains that an active service connection is required before saving", async () => {
    vi.mocked(getWorkflowCatalogue).mockResolvedValue([
      {
        id: "gmail",
        name: { en: "Gmail" },
        auth: { kind: "oauth2", provider: "google", scopes: [] },
        actions: [
          {
            id: "gmail.email_received",
            service: "gmail",
            description: { en: "New email" },
            params: [],
          },
        ],
        reactions: [
          {
            id: "gmail.send_email",
            service: "gmail",
            description: { en: "Send an email" },
            params: [],
          },
        ],
      },
    ]);
    vi.mocked(listConnections).mockResolvedValue([]);

    render(<EditWorkflow />);

    fireEvent.click(await screen.findByRole("button", { name: /New email/ }));
    expect(
      screen.getByRole("link", { name: /Connect Google account/ }),
    ).toHaveAttribute("href", "/api/v1/oauth/google/start");

    fireEvent.change(screen.getByRole("textbox", { name: "Workflow name" }), {
      target: { value: "Gmail workflow" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Close settings" }));
    fireEvent.click(screen.getByRole("tab", { name: "Reactions" }));
    fireEvent.click(screen.getByRole("button", { name: /Send an email/ }));
    fireEvent.click(screen.getByRole("button", { name: "Close settings" }));
    fireEvent.click(screen.getByRole("button", { name: "Save workflow" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Connect an active Gmail account before saving.",
    );
    expect(createWorkflow).not.toHaveBeenCalled();
  });

  it("deletes the trigger, a reaction, and a condition with its branch actions", async () => {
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
            outputs: [
              { key: "subject", type: "string", label: { en: "Subject" } },
            ],
          },
        ],
        reactions: [
          {
            id: "mail.reply",
            service: "mail",
            description: { en: "Send a reply" },
            params: [],
          },
        ],
      },
    ]);
    vi.mocked(listConnections).mockResolvedValue([]);

    render(<EditWorkflow />);

    fireEvent.click(await screen.findByRole("button", { name: /New email/ }));
    fireEvent.click(screen.getByRole("button", { name: "Delete trigger" }));
    expect(screen.getByText("Choose a trigger")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /New email/ }));
    fireEvent.click(screen.getByRole("button", { name: "Close settings" }));
    fireEvent.click(screen.getByRole("tab", { name: "Conditions" }));
    fireEvent.click(
      screen.getByRole("button", { name: /If \/ else condition/ }),
    );
    fireEvent.click(screen.getByRole("button", { name: "Close settings" }));

    fireEvent.click(screen.getByRole("tab", { name: "Reactions" }));
    fireEvent.click(screen.getByRole("button", { name: /Send a reply/ }));
    fireEvent.click(screen.getByRole("button", { name: "Delete action" }));
    expect(
      screen.queryByRole("button", { name: /Send a reply/ }),
    ).toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", { name: /Choose a path based on your data/ }),
    );
    fireEvent.click(screen.getByRole("button", { name: "Delete condition" }));

    expect(
      screen.queryByRole("button", {
        name: /Choose a path based on your data/,
      }),
    ).not.toBeInTheDocument();
    expect(screen.getByText(/end of workflow/i)).toBeInTheDocument();
  });

  it("loads an existing workflow and saves changes to its existing id", async () => {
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
            outputs: [
              { key: "subject", type: "string", label: { en: "Subject" } },
            ],
          },
        ],
        reactions: [
          {
            id: "mail.reply",
            service: "mail",
            description: { en: "Send a reply" },
            params: [],
            outputs: [],
          },
        ],
      },
    ]);
    vi.mocked(getWorkflow).mockResolvedValue({
      id: "workflow-42",
      name: "Existing workflow",
      enabled: false,
      version: 2,
      definition: {
        schema_version: 1,
        trigger: { action: "mail.received", params: {} },
        body: {
          steps: [],
          branch: {
            id: "node_4",
            predicate: {
              all: [
                {
                  left: { ref: "trigger.subject" },
                  op: "equals",
                  right: { literal: "urgent" },
                },
              ],
            },
            then: {
              steps: [{ id: "node_5", reaction: "mail.reply", params: {} }],
            },
            else: { steps: [] },
          },
        },
      },
    });
    vi.mocked(listConnections).mockResolvedValue([]);
    vi.mocked(updateWorkflow).mockResolvedValue();
    const onBack = vi.fn();

    render(<EditWorkflow workflowId="workflow-42" onBack={onBack} />);

    expect(
      await screen.findByRole("textbox", { name: "Workflow name" }),
    ).toHaveValue("Existing workflow");
    expect(
      screen.getByRole("button", { name: /New email/ }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /Send a reply/ }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /Choose a path based on your data/ }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Close settings" }));
    fireEvent.click(screen.getByRole("button", { name: "Save changes" }));

    await waitFor(() => expect(updateWorkflow).toHaveBeenCalledOnce());
    expect(updateWorkflow).toHaveBeenCalledWith(
      "workflow-42",
      "Existing workflow",
      expect.objectContaining({
        trigger: { action: "mail.received", params: {} },
        body: {
          steps: [],
          branch: expect.objectContaining({
            id: "node_4",
            predicate: {
              all: [
                {
                  left: { ref: "trigger.subject" },
                  op: "equals",
                  right: { literal: "urgent" },
                },
              ],
            },
            then: {
              steps: [{ id: "node_5", reaction: "mail.reply", params: {} }],
            },
            else: { steps: [] },
          }),
        },
      }),
    );
    expect(onBack).toHaveBeenCalledOnce();
  });
});
