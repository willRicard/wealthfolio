/**
 * Two-factor (TOTP) sign-in and authenticator management.
 *
 * These call `fetch` directly rather than going through `@/adapters`, for the
 * same reason `features/passkeys/api.ts` and `auth-context.tsx` do: they run
 * before a profile scope exists, and they are web-only — the desktop build
 * never mounts `AuthGate`. Keeping them out of `adapters/` (and out of any
 * `features/*\/adapters/` directory) also keeps them out of
 * `adapter-command-parity.test.ts`, which would otherwise require a matching
 * Tauri command for each one.
 */

const LOGIN_URL = "/api/v1/auth/login/totp";
const MANAGE_BASE = "/api/v1/totp";

export interface TotpStatus {
  configured: boolean;
  enrolled: boolean;
  createdAt: string | null;
  otpauthUri: string | null;
  secret: string | null;
}

export interface TotpEnrollmentStart {
  secret: string;
  otpauthUri: string;
}

export class TotpRequestError extends Error {
  readonly status: number;

  constructor(status: number, message: string) {
    super(message);
    this.name = "TotpRequestError";
    this.status = status;
  }
}

async function request<T>(url: string, init?: RequestInit): Promise<T> {
  const response = await fetch(url, {
    credentials: "same-origin",
    ...init,
    headers:
      init?.body === undefined
        ? init?.headers
        : { "Content-Type": "application/json", ...init?.headers },
  });

  if (!response.ok) {
    let message = `Request failed (${response.status})`;
    try {
      const body: unknown = await response.json();
      if (
        body !== null &&
        typeof body === "object" &&
        "message" in body &&
        typeof body.message === "string" &&
        body.message.length > 0
      ) {
        message = body.message;
      }
    } catch {
      // A non-JSON error body (a proxy page, say) leaves the status message.
    }
    throw new TotpRequestError(response.status, message);
  }

  if (response.status === 204) return undefined as T;
  return (await response.json()) as T;
}

export function signInWithTotp(code: string): Promise<{ expiresIn: number }> {
  return request(LOGIN_URL, {
    method: "POST",
    body: JSON.stringify({ code }),
  });
}

export function fetchTotpStatus(): Promise<TotpStatus> {
  return request(MANAGE_BASE);
}

export function startTotpEnrollment(): Promise<TotpEnrollmentStart> {
  return request(`${MANAGE_BASE}/enroll/start`, { method: "POST" });
}

export function confirmTotpEnrollment(code: string): Promise<TotpStatus> {
  return request(`${MANAGE_BASE}/enroll/confirm`, {
    method: "POST",
    body: JSON.stringify({ code }),
  });
}
