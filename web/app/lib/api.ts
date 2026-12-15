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
export const getSession = () => api("/session", "GET");

export interface WorkflowSummary {
  id: string;
  name: string;
  enabled: boolean;
  version: number;
  trigger_action: string | null;
  latest_run_status?: string | null;
  latest_run_at?: string | null;
  created_at: string;
  updated_at: string;
}

export interface WorkflowRun {
  id: string;
  status: "queued" | "running" | "succeeded" | "failed" | "no_action";
  error_code: string | null;
  created_at: string;
  started_at: string | null;
  finished_at: string | null;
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

export interface WorkflowView {
  id: string;
  name: string;
  enabled: boolean;
  version: number;
  definition: WorkflowDefinition;
}

export type WorkflowOperator =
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

export type WorkflowOperand =
  { ref: string } | { literal: string | number | boolean | null };

export interface WorkflowClause {
  left: WorkflowOperand;
  op: WorkflowOperator;
  right?: WorkflowOperand;
}

export interface WorkflowCondition {
  id: string;
  predicate: { all: WorkflowClause[] } | { any: WorkflowClause[] };
  then: WorkflowSequence;
  else: WorkflowSequence;
}

export interface WorkflowReaction {
  id: string;
  reaction: string;
  connection_id?: string;
  params: Record<string, unknown>;
}

export interface WorkflowOutput {
  key: string;
  type: string;
  label: Record<string, string>;
}

export interface WorkflowSequence {
  steps: WorkflowReaction[];
  branch?: WorkflowCondition;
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

export async function getWorkflow(id: string): Promise<WorkflowView> {
  const response = await api(`/workflows/${encodeURIComponent(id)}`, "GET");
  return (await response.json()) as WorkflowView;
}

export async function updateWorkflow(
  id: string,
  name: string,
  definition: WorkflowDefinition,
): Promise<void> {
  await api(`/workflows/${encodeURIComponent(id)}`, "PUT", {
    name,
    definition,
  });
}

export async function deleteWorkflow(id: string): Promise<void> {
  await api(`/workflows/${encodeURIComponent(id)}`, "DELETE");
}

export async function listWorkflows(): Promise<WorkflowSummary[]> {
  const response = await api("/workflows", "GET");
  return (await response.json()) as WorkflowSummary[];
}

export async function listWorkflowRuns(id: string): Promise<WorkflowRun[]> {
  const response = await api(
    `/workflows/${encodeURIComponent(id)}/runs`,
    "GET",
  );
  return (await response.json()) as WorkflowRun[];
}

export async function setWorkflowEnabled(
  id: string,
  enabled: boolean,
): Promise<void> {
  await api(`/workflows/${encodeURIComponent(id)}`, "PATCH", { enabled });
}
