import { useEffect, useRef, useState, type SubmitEvent } from "react";
import { login } from "../lib/api";

const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

type Status = "idle" | "submitting" | "success" | "error";
type TouchedFields = { email?: boolean; password?: boolean };

interface LoginProps {
  onSuccess?: () => void;
}

export default function Login({ onSuccess }: LoginProps = {}) {
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [showPassword, setShowPassword] = useState(false);
  const [touched, setTouched] = useState<TouchedFields>({});
  const [status, setStatus] = useState<Status>("idle");
  const [errorMessage, setErrorMessage] = useState("");
  const emailRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    emailRef.current?.focus();
  }, []);

  const emailError =
    touched.email && !EMAIL_RE.test(email) ? "Enter a valid email address" : "";
  const passwordError =
    touched.password && password.length === 0 ? "Password is required" : "";
  const canSubmit =
    EMAIL_RE.test(email) && password.length > 0 && status !== "submitting";

  async function handleSubmit(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    setTouched({ email: true, password: true });

    if (!EMAIL_RE.test(email) || password.length === 0) return;

    setStatus("submitting");
    setErrorMessage("");
    try {
      await login(email, password);
      setStatus("success");
      onSuccess?.();
    } catch (error: unknown) {
      console.error(error);
      setStatus("error");
      setErrorMessage(
        error instanceof Error && error.message
          ? error.message
          : "Couldn't sign you in. Check your details and try again.",
      );
    }
  }

  return (
    <div className="mrd-root">
      <aside className="mrd-brief">
        <div>
          <p className="mrd-Headline">AREHAJ</p>
          <p className="mrd-description">Your workspace, ready when you are.</p>
        </div>
      </aside>

      <main className="mrd-panel">
        <form className="mrd-form-wrap" onSubmit={handleSubmit} noValidate>
          <div className="mrd-heading">
            <p className="mrd-eyebrow">WELCOME BACK</p>
            <h1 className="mrd-title">Sign in to your account</h1>
            <p className="mrd-subtitle">Enter your details to continue.</p>
          </div>

          {status === "error" && (
            <p className="mrd-banner" role="alert">
              {errorMessage}
            </p>
          )}
          {status === "success" && (
            <p className="mrd-banner success" role="status">
              Signed in successfully.
            </p>
          )}

          <div className="mrd-field">
            <label className="mrd-label" htmlFor="mrd-email">
              Email
            </label>
            <div className={`mrd-input-row ${emailError ? "has-error" : ""}`}>
              <input
                ref={emailRef}
                id="mrd-email"
                className="mrd-input"
                type="email"
                autoComplete="email"
                placeholder="you@company.com"
                value={email}
                onChange={(event) => setEmail(event.target.value)}
                onBlur={() =>
                  setTouched((current) => ({ ...current, email: true }))
                }
                aria-invalid={Boolean(emailError)}
                aria-describedby={emailError ? "mrd-email-error" : undefined}
              />
            </div>
            {emailError && (
              <p className="mrd-error-text" id="mrd-email-error">
                {emailError}
              </p>
            )}
          </div>

          <div className="mrd-field">
            <label className="mrd-label" htmlFor="mrd-password">
              Password
            </label>
            <div
              className={`mrd-input-row ${passwordError ? "has-error" : ""}`}
            >
              <input
                id="mrd-password"
                className="mrd-input"
                type={showPassword ? "text" : "password"}
                autoComplete="current-password"
                placeholder="Enter your password"
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                onBlur={() =>
                  setTouched((current) => ({ ...current, password: true }))
                }
                aria-invalid={Boolean(passwordError)}
                aria-describedby={
                  passwordError ? "mrd-password-error" : undefined
                }
              />
              <button
                type="button"
                className="mrd-toggle"
                onClick={() => setShowPassword((shown) => !shown)}
                aria-pressed={showPassword}
                aria-label={showPassword ? "Hide password" : "Show password"}
              >
                {showPassword ? "Hide" : "Show"}
              </button>
            </div>
            {passwordError && (
              <p className="mrd-error-text" id="mrd-password-error">
                {passwordError}
              </p>
            )}
          </div>

          <button type="submit" className="mrd-submit" disabled={!canSubmit}>
            {status === "submitting" ? "Signing in…" : "Sign in"}
          </button>

          <p className="mrd-footer">
            Don't have an account? <a href="/register">Create one</a>
          </p>
        </form>
      </main>
    </div>
  );
}
