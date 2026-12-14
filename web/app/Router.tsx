import { useEffect, useState } from "react";
import { ApiError, getSession } from "./lib/api";
import Dashboard from "./dashboard/page";
import EditWorkflow from "./edit/page";
import WorkflowHistory from "./history/page";
import Login from "./login/page";
import Register from "./register/page";

export default function Router() {
  const [path, setPath] = useState(window.location.pathname);
  const [sessionStatus, setSessionStatus] = useState<
    "authenticated" | "error" | null
  >(null);
  const normalizedPath = path.replace(/\/+$/, "") || "/";
  const workflowEditMatch = normalizedPath.match(/^\/edit\/([^/]+)$/);
  const workflowHistoryMatch = normalizedPath.match(/^\/history\/([^/]+)$/);
  const requiresAuth =
    normalizedPath === "/dashboard" ||
    normalizedPath === "/edit" ||
    workflowEditMatch !== null ||
    workflowHistoryMatch !== null;
  const isKnownPath =
    ["/", "/login", "/register", "/dashboard", "/edit"].includes(
      normalizedPath,
    ) ||
    workflowEditMatch !== null ||
    workflowHistoryMatch !== null;

  useEffect(() => {
    const handlePopState = () => setPath(window.location.pathname);
    window.addEventListener("popstate", handlePopState);
    return () => window.removeEventListener("popstate", handlePopState);
  }, []);

  useEffect(() => {
    if (isKnownPath) return;
    window.history.replaceState({}, "", "/");
  }, [isKnownPath]);

  useEffect(() => {
    if (!requiresAuth) return;

    let active = true;

    getSession()
      .then(() => {
        if (active) setSessionStatus("authenticated");
      })
      .catch((reason: unknown) => {
        if (!active) return;
        if (reason instanceof ApiError && reason.status === 401) {
          window.history.replaceState({}, "", "/");
          setPath("/");
        } else {
          setSessionStatus("error");
        }
      });

    return () => {
      active = false;
      setSessionStatus(null);
    };
  }, [requiresAuth]);

  function navigate(nextPath: string) {
    window.history.pushState({}, "", nextPath);
    setPath(nextPath);
  }

  if (requiresAuth && sessionStatus === null) {
    return <main aria-busy="true">Checking your session...</main>;
  }
  if (requiresAuth && sessionStatus === "error") {
    return (
      <main role="alert">
        Couldn't verify your session. Refresh the page to try again.
      </main>
    );
  }
  if (normalizedPath === "/dashboard") {
    return (
      <Dashboard
        onCreateWorkflow={() => navigate("/edit")}
        onEditWorkflow={(workflowId) =>
          navigate(`/edit/${encodeURIComponent(workflowId)}`)
        }
        onHistoryWorkflow={(workflowId) =>
          navigate(`/history/${encodeURIComponent(workflowId)}`)
        }
      />
    );
  }
  if (workflowHistoryMatch) {
    return (
      <WorkflowHistory
        workflowId={decodeURIComponent(workflowHistoryMatch[1])}
        onBack={() => navigate("/dashboard")}
      />
    );
  }
  if (normalizedPath === "/edit") {
    return <EditWorkflow onBack={() => navigate("/dashboard")} />;
  }
  if (workflowEditMatch) {
    return (
      <EditWorkflow
        workflowId={decodeURIComponent(workflowEditMatch[1])}
        onBack={() => navigate("/dashboard")}
      />
    );
  }
  if (normalizedPath === "/register") return <Register />;
  return <Login onSuccess={() => navigate("/dashboard")} />;
}
