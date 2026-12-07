import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import Login from "./login/page";
import Register from "./register/page";
import "./styles.css";

const isRegisterPage = window.location.pathname.replace(/\/+$/, "") === "/register";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {isRegisterPage ? <Register /> : <Login />}
  </StrictMode>,
);
