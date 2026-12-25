import { z } from "zod";

const CSRF_STORAGE_KEY = "lieshees.csrf";

const errorEnvelopeSchema = z.object({
  error: z.object({
    code: z.string(),
    message: z.string(),
    details: z.unknown().optional(),
    request_id: z.string().optional(),
  }),
});

let csrfToken: string | null = null;
let unauthorizedHandler: (() => void) | null = null;

export class ApiError extends Error {
  status: number;
  code: string;
  details: unknown;
  requestId: string | null;

  constructor(input: {
    status: number;
    code: string;
    message: string;
    details?: unknown;
    requestId?: string | null;
  }) {
    super(input.message);
    this.name = "ApiError";
    this.status = input.status;
    this.code = input.code;
    this.details = input.details ?? null;
    this.requestId = input.requestId ?? null;
  }
}


export function getCsrfToken(): string | null {
  if (csrfToken) return csrfToken;
  if (typeof window === "undefined") return null;
  try {
    csrfToken = window.sessionStorage.getItem(CSRF_STORAGE_KEY);
  } catch {
    csrfToken = null;
  }
  return csrfToken;
}

export function setCsrfToken(token: string | null): void {
  csrfToken = token;
  if (typeof window === "undefined") return;
  try {
    if (token) {
      window.sessionStorage.setItem(CSRF_STORAGE_KEY, token);
    } else {
      window.sessionStorage.removeItem(CSRF_STORAGE_KEY);
    }
  } catch {
    // Storage can be unavailable in private or embedded contexts; memory still works.
  }
}

export function setUnauthorizedHandler(handler: (() => void) | null): void {
  unauthorizedHandler = handler;
}

export function errorMessage(error: unknown): string {
  if (error instanceof ApiError) return error.message;
  if (error instanceof Error) return error.message;
  return "An unexpected error occurred.";
}

export function buildQuery(
  params: Record<string, string | number | boolean | null | undefined>,
): string {
  const query = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value === null || value === undefined || value === "") continue;
    query.set(key, String(value));
  }
  return query.toString();
}

interface ApiFetchOptions extends Omit<RequestInit, "body"> {
  json?: unknown;
  body?: BodyInit | null;
  handleUnauthorized?: boolean;
}

export async function apiFetch<T>(
  path: string,
  options: ApiFetchOptions = {},
): Promise<T> {
  const {
    json,
    body,
    headers: inputHeaders,
    handleUnauthorized = true,
    ...init
  } = options;
  const method = (init.method ?? "GET").toUpperCase();
  const headers = new Headers(inputHeaders);
  headers.set("Accept", "application/json");

  let requestBody = body;
  if (json !== undefined) {
    headers.set("Content-Type", "application/json");
    requestBody = JSON.stringify(json);
  }

  if (!["GET", "HEAD", "OPTIONS"].includes(method)) {
    const token = getCsrfToken();
    if (token) headers.set("X-CSRF-Token", token);
  }

  let response: Response;
  try {
    response = await fetch(path, {
      ...init,
      method,
      headers,
      body: requestBody,
      credentials: "include",
    });
  } catch {
    throw new ApiError({
      status: 0,
      code: "network_error",
      message:
        "Cannot reach the Lieshees backend. Check the server and browser extensions blocking requests.",
    });
  }

  const text = await response.text();
  let payload: unknown = null;
  if (text) {
    try {
      payload = JSON.parse(text);
    } catch {
      payload = text;
    }
  }

  if (!response.ok) {
    const parsedError = errorEnvelopeSchema.safeParse(payload);
    const error = parsedError.success ? parsedError.data.error : null;
    const message =
      error?.message ?? `Request failed with status ${response.status}.`;
    const code = error?.code ?? `http_${response.status}`;
    const requestId =
      error?.request_id ?? response.headers.get("x-request-id");

    if (response.status === 401 && handleUnauthorized) {
      unauthorizedHandler?.();
    }

    throw new ApiError({
      status: response.status,
      code,
      message,
      details: error?.details,
      requestId,
    });
  }

  return payload as T;
}
