"use client";

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import {
  ApiError,
  apiFetch,
  errorMessage,
  getCsrfToken,
  setCsrfToken,
  setUnauthorizedHandler,
} from "@/lib/api";
import type {
  AdminUser,
  AuthSession,
  LoginRequest,
  LoginResponse,
} from "@/lib/types";

type AuthStatus = "loading" | "authenticated" | "unauthenticated" | "unreachable";

interface LoginCredentials {
  username: string;
  password: string;
  mode: "totp" | "recovery";
  factor: string;
}

interface AuthContextValue {
  status: AuthStatus;
  user: AdminUser | null;
  authMethod: string | null;
  expiresAt: string | null;
  connectionError: string | null;
  reauthMessage: string | null;
  login: (credentials: LoginCredentials) => Promise<void>;
  logout: () => Promise<void>;
  retry: () => void;
}

const AuthContext = createContext<AuthContextValue | null>(null);

export function AuthProvider({ children }: { children: ReactNode }) {
  const [status, setStatus] = useState<AuthStatus>("loading");
  const [user, setUser] = useState<AdminUser | null>(null);
  const [authMethod, setAuthMethod] = useState<string | null>(null);
  const [expiresAt, setExpiresAt] = useState<string | null>(null);
  const [connectionError, setConnectionError] = useState<string | null>(null);
  const [reauthMessage, setReauthMessage] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    setUnauthorizedHandler(() => {
      setCsrfToken(null);
      setUser(null);
      setAuthMethod(null);
      setExpiresAt(null);
      setReauthMessage(
        "Your session expired or is no longer valid. Sign in again to continue.",
      );
      setStatus("unauthenticated");
    });
    return () => setUnauthorizedHandler(null);
  }, []);

  useEffect(() => {
    let cancelled = false;
    setStatus("loading");
    setConnectionError(null);

    apiFetch<AuthSession>("/api/v1/auth/session", {
      handleUnauthorized: false,
    })
      .then((session) => {
        if (cancelled) return;
        if (session.auth === "session" && !getCsrfToken()) {
          setUser(null);
          setAuthMethod(null);
          setExpiresAt(null);
          setReauthMessage(
            "This browser still has a session cookie, but the CSRF token is missing. Sign in again to continue.",
          );
          setStatus("unauthenticated");
          return;
        }
        setUser(session.user);
        setAuthMethod(session.auth);
        setExpiresAt(session.expires_at);
        setReauthMessage(null);
        setStatus("authenticated");
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        if (error instanceof ApiError && error.status === 401) {
          setUser(null);
          setAuthMethod(null);
          setExpiresAt(null);
          setStatus("unauthenticated");
          return;
        }
        setConnectionError(errorMessage(error));
        setStatus("unreachable");
      });

    return () => {
      cancelled = true;
    };
  }, [attempt]);

  const login = useCallback(async (credentials: LoginCredentials) => {
    const request: LoginRequest = {
      username: credentials.username,
      password: credentials.password,
      ...(credentials.mode === "totp"
        ? { totp_code: credentials.factor }
        : { recovery_code: credentials.factor }),
    };
    const response = await apiFetch<LoginResponse>("/api/v1/auth/login", {
      method: "POST",
      json: request,
      handleUnauthorized: false,
    });
    setCsrfToken(response.csrf_token);
    setUser(response.user);
    setAuthMethod("session");
    setExpiresAt(response.expires_at);
    setConnectionError(null);
    setReauthMessage(null);
    setStatus("authenticated");
  }, []);

  const logout = useCallback(async () => {
    try {
      await apiFetch("/api/v1/auth/logout", {
        method: "POST",
        handleUnauthorized: false,
      });
    } catch {
      // Clear local state even when the backend is unreachable or the session expired.
    }
    setCsrfToken(null);
    setUser(null);
    setAuthMethod(null);
    setExpiresAt(null);
    setReauthMessage(null);
    setStatus("unauthenticated");
  }, []);

  const retry = useCallback(() => setAttempt((value) => value + 1), []);

  const value = useMemo<AuthContextValue>(
    () => ({
      status,
      user,
      authMethod,
      expiresAt,
      connectionError,
      reauthMessage,
      login,
      logout,
      retry,
    }),
    [
      status,
      user,
      authMethod,
      expiresAt,
      connectionError,
      reauthMessage,
      login,
      logout,
      retry,
    ],
  );

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}

export function useAuth(): AuthContextValue {
  const context = useContext(AuthContext);
  if (!context) {
    throw new Error("useAuth must be used inside AuthProvider.");
  }
  return context;
}
