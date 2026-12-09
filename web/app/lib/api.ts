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

export async function listWorkflows(): Promise<WorkflowSummary[]> {
  const response = await api("/workflows", "GET");
  return (await response.json()) as WorkflowSummary[];
}
