import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
//import App from "./App";
import Register from "./register/page";
import "./styles.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Register />
  </StrictMode>,
);
