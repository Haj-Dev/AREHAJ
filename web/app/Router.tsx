import { useEffect, useState } from "react";
import Dashboard from "./dashboard/page";
import EditWorkflow from "./edit/page";
import Login from "./login/page";
import Register from "./register/page";

export default function Router() {
  const [path, setPath] = useState(window.location.pathname);

  useEffect(() => {
    const handlePopState = () => setPath(window.location.pathname);
    window.addEventListener("popstate", handlePopState);
    return () => window.removeEventListener("popstate", handlePopState);
  }, []);

  function navigate(nextPath: string) {
    window.history.pushState({}, "", nextPath);
    setPath(nextPath);
  }

  const normalizedPath = path.replace(/\/+$/, "") || "/";
  if (normalizedPath === "/dashboard") {
    return (
      <Dashboard
        onCreateWorkflow={() => navigate("/edit")}
        onEditWorkflow={(workflowId) =>
          navigate(`/edit/${encodeURIComponent(workflowId)}`)
        }
      />
    );
  }
  if (normalizedPath === "/edit") {
    return <EditWorkflow onBack={() => navigate("/dashboard")} />;
  }
  const workflowEditMatch = normalizedPath.match(/^\/edit\/([^/]+)$/);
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
