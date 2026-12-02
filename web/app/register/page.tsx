'use client';
import { useState, useRef, useEffect, SubmitEvent } from "react";

const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

type Status = "idle" | "submitting" | "success" | "error";

interface RegisterPayload {
    email: string;
    password: string;
}

interface RegisterProps {
    onSubmit?: (payload: RegisterPayload) => Promise<void> | void;
}

interface TouchedFields {
    email?: boolean;
    password?: boolean;
    confirmPassword?: boolean;
}

export default function Register({ onSubmit }: RegisterProps = {}) {
    const [email, setEmail] = useState<string>("");
    const [password, setPassword] = useState<string>("");
    const [showPassword, setShowPassword] = useState<boolean>(false);
    const [confirmPassword, setConfirmPassword] = useState<string>("");
    const [touched, setTouched] = useState<TouchedFields>({});
    const [status, setStatus] = useState<Status>("idle");
    const [errorMessage, setErrorMessage] = useState<string>("");
    const emailRef = useRef<HTMLInputElement>(null);

    useEffect(() => {
        emailRef.current?.focus();
    }, []);

    const emailError = touched.email && !EMAIL_RE.test(email) ? "Enter a valid email address" : "";
    const passwordError = touched.password && password.length === 0 ? "Password is required" : "";

    const canSubmit = EMAIL_RE.test(email) && password.length > 0 && status !== "submitting";

    async function fetchRegister(): Promise<void> {
        const res = await fetch("http://localhost:8000/api/v1/register", {
            method: "POST",
            headers: {
                "Content-Type": "application/json",
            },
            body: JSON.stringify({ email, password }),
        });
        if (!res.ok) {
            throw new Error("Registration failed");
        }
        await res.json();
        window.location.href = "/login";
    }

    async function handleSubmit(e: SubmitEvent<HTMLFormElement>): Promise<void> {
        e.preventDefault();
        setTouched({ email: true, password: true });
        if (!EMAIL_RE.test(email) || password.length === 0) return;

        setStatus("submitting");
        setErrorMessage("");
        try {
            if (onSubmit) {
                await onSubmit({ email, password });
                setStatus("success");
            } else {
                await fetchRegister();
            }
        } catch (err: unknown) {
            console.error(err);
            setStatus("error");
            setErrorMessage(
                err instanceof Error && err.message
                    ? err.message
                    : "Couldn't register you in. Check your details and try again"
            );
        }
    }

    return (
        <div className="mrd-root">
            <aside className="mrd-brief">
                <div>
                    <p className="mrd-Headline">AREHAJ</p>
                    <svg className="mrd-spark" viewBox="0 0 360 110" aria-hidden="true">
                    </svg>
                </div>
            </aside>
            <main className="mrd-panel">
                <form className="mrd-form-wrap" onSubmit={handleSubmit} noValidate>
                    <h1 className="mrd-title">Register</h1>

                    {status === "error" && (
                        <p className="mrd-banner" role="alert">
                            {errorMessage}
                        </p>
                    )}
                    {status === "success" && (
                        <p className="mrd-banner success" role="status">
                            Registration successful. Taking you to your dashboard…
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
                                onChange={(e) => setEmail(e.target.value)}
                                onBlur={() => setTouched((t) => ({ ...t, email: true }))}
                                aria-invalid={!!emailError}
                                aria-describedby={emailError ? "mrd-email-error" : undefined}
                            />
                        </div>
                        {emailError && (
                            <p className="mrd-error-text" id="mrd-email-error">
                                {emailError}
                            </p>
                        )}
                    </div>

                    <div className="mrd-row-between">
                        <button
                            type="button"
                            className="mrd-link"
                            onClick={() => (window.location.href = "/login")}
                        >
                            Already have an account? Sign in
                        </button>
                    </div>

                    <div className="mrd-field">
                        <label className="mrd-label" htmlFor="mrd-password">
                            Password
                        </label>
                        <div className={`mrd-input-row ${passwordError ? "has-error" : ""}`}>
                            <input
                                id="mrd-password"
                                className="mrd-input"
                                type={showPassword ? "text" : "password"}
                                autoComplete="new-password"
                                placeholder="••••••••"
                                value={password}
                                onChange={(e) => setPassword(e.target.value)}
                                onBlur={() => setTouched((t) => ({ ...t, password: true }))}
                                aria-invalid={!!passwordError}
                                aria-describedby={passwordError ? "mrd-password-error" : undefined}
                            />
                            <button
                                type="button"
                                className="mrd-toggle"
                                onClick={() => setShowPassword((s) => !s)}
                                aria-pressed={showPassword}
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

                    <div className="mrd-field">
                        <label className="mrd-label" htmlFor="mrd-confirm-password">
                            Confirm Password
                        </label>
                        <div className={`mrd-input-row ${passwordError ? "has-error" : ""}`}>
                            <input
                                id="mrd-confirm-password"
                                className="mrd-input"
                                type={showPassword ? "text" : "password"}
                                autoComplete="new-password"
                                placeholder="••••••••"
                                value={confirmPassword}
                                onChange={(e) => setConfirmPassword(e.target.value)}
                                onBlur={() => setTouched((t) => ({ ...t, confirmPassword: true }))}
                                aria-invalid={!!passwordError}
                                aria-describedby={passwordError ? "mrd-confirm-password-error" : undefined}
                            />
                        </div>
                        {passwordError && (
                            <p className="mrd-error-text" id="mrd-confirm-password-error">
                                {passwordError}
                            </p>
                        )}
                    </div>

                    <button type="submit" className="mrd-submit" disabled={!canSubmit}>
                        {status === "submitting" ? "Registering…" : "Register"}
                    </button>
                </form>
            </main>
        </div>
    );
}