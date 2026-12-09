export class ApiError extends Error {
  constructor(
    public status: number,
    message: string,
  ) {
    super(message);
  }
}

export async function api(
  path: string,
  method = "POST",
  body?: unknown,
): Promise<Response> {
  const res = await fetch(`/api/v1${path}`, {
    method,
    credentials: "include",
    headers: body ? { "Content-Type": "application/json" } : undefined,
    body: body ? JSON.stringify(body) : undefined,
  });
  if (!res.ok) {
    const text = await res.text();
    throw new ApiError(res.status, text || `Error ${res.status}`);
  }
  return res;
}

export const register = (email: string, password: string) =>
  api("/user/register", "POST", { email, password });
export const login = (email: string, password: string) =>
  api("/user/login", "POST", { email, password });
export const logout = () => api("/user/logout", "POST");
export const deleteMe = () => api("/user/delete_me", "DELETE");

export interface WorkflowSummary {
  id: string;
  name: string;
  enabled: boolean;
  version: number;
  trigger_action: string | null;
  created_at: string;
  updated_at: string;
}

export interface WorkflowDefinition {
  schema_version: number;
  trigger: {
    action: string;
    connection_id?: string;
    params: Record<string, unknown>;
  };
  body: WorkflowSequence;
}

export interface WorkflowOutput {
  key: string;
  type: string;
  label: Record<string, string>;
}

export interface WorkflowSequence {
  steps: Array<{
    id: string;
    reaction: string;
    connection_id?: string;
    params: Record<string, unknown>;
  }>;
  branch?: {
    id: string;
    predicate: {
      all: Array<{
        left: { ref: string };
        op:
          | "equals"
          | "not_equals"
          | "contains"
          | "not_contains"
          | "starts_with"
          | "ends_with"
          | "gt"
          | "gte"
          | "lt"
          | "lte"
          | "is_empty"
          | "is_not_empty";
        right?: { literal: string | number | boolean };
      }>;
    };
    then: WorkflowSequence;
    else: WorkflowSequence;
  };
}

export interface WorkflowParameter {
  key: string;
  type: string;
  required: boolean;
  label: Record<string, string>;
  options?: string[] | null;
}

export interface WorkflowNodeDescriptor {
  id: string;
  service: string;
  description: Record<string, string>;
  params: WorkflowParameter[];
  outputs?: WorkflowOutput[];
}

export interface WorkflowService {
  id: string;
  name: Record<string, string>;
  auth:
    | { kind: "none" }
    | { kind: "oauth2"; provider: string; scopes: string[] }
    | { kind: "api_key" };
  actions: WorkflowNodeDescriptor[];
  reactions: WorkflowNodeDescriptor[];
}

export interface WorkflowConnection {
  id: string;
  service: string;
  external_account: string;
  status: string;
}

export async function getWorkflowCatalogue(): Promise<WorkflowService[]> {
  const response = await api("/catalogue", "GET");
  const catalogue: { services: WorkflowService[] } = await response.json();
  return catalogue.services;
}

export async function listConnections(): Promise<WorkflowConnection[]> {
  const response = await api("/connections", "GET");
  return (await response.json()) as WorkflowConnection[];
}

export async function createWorkflow(
  name: string,
  definition: WorkflowDefinition,
): Promise<void> {
  await api("/workflows", "POST", { name, definition });
}

export async function listWorkflows(): Promise<WorkflowSummary[]> {
  const response = await api("/workflows", "GET");
  return (await response.json()) as WorkflowSummary[];
}

export async function setWorkflowEnabled(
  id: string,
  enabled: boolean,
): Promise<void> {
  await api(`/workflows/${id}`, "PATCH", { enabled });
}
