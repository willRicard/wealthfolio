import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { LoginPage } from "@/pages/auth/login-page";
import { AuthGate, AuthProvider } from "./auth-context";

vi.mock("@/lib/reload-application", () => ({ reloadApplication: vi.fn() }));
vi.mock("@/adapters", () => ({ isWeb: true, isTauri: false }));
vi.mock("@/features/profiles/session", () => ({
  revokeProfileSession: vi.fn(),
  hasProfileSession: vi.fn(() => false),
}));
vi.mock("@simplewebauthn/browser", () => ({
  startAuthentication: vi.fn(),
  startRegistration: vi.fn(),
  browserSupportsWebAuthn: () => false,
  browserSupportsWebAuthnAutofill: () => Promise.resolve(false),
  WebAuthnAbortService: {
    cancelCeremony: vi.fn(),
    createNewAbortSignal: () => new AbortController().signal,
  },
}));

const PASSWORD = "correct horse battery staple";

function routeFetch(
  overrides: Partial<Record<"login" | "totp" | "me", () => Response>> = {},
  statusBody: Record<string, unknown> = {},
) {
  let authenticated = false;
  return vi.fn((input: RequestInfo | URL) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;

    if (url.endsWith("/auth/status")) {
      return Promise.resolve(
        Response.json({
          requiresPassword: true,
          oidcEnabled: false,
          totpEnrolled: true,
          ...statusBody,
        }),
      );
    }
    if (url.endsWith("/auth/me")) {
      if (overrides.me) return Promise.resolve(overrides.me());
      return Promise.resolve(
        authenticated
          ? Response.json({ authenticated: true })
          : new Response(null, { status: 401 }),
      );
    }
    if (url.endsWith("/auth/login/totp")) {
      const response =
        overrides.totp?.() ?? Response.json({ authenticated: true, expiresIn: 3600 });
      if (response.ok) authenticated = true;
      return Promise.resolve(response);
    }
    if (url.endsWith("/auth/login")) {
      return Promise.resolve(
        overrides.login?.() ?? Response.json({ authenticated: false, totpRequired: true }),
      );
    }
    return Promise.resolve(new Response(null, { status: 404 }));
  });
}

function mount(fetchImpl: ReturnType<typeof routeFetch>) {
  vi.stubGlobal("fetch", fetchImpl);
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <AuthProvider>
        <AuthGate fallback={<LoginPage />}>
          <div>Private portfolio</div>
        </AuthGate>
      </AuthProvider>
    </QueryClientProvider>,
  );
}

async function submitPassword() {
  const input = await screen.findByTestId("login-password-input");
  fireEvent.change(input, { target: { value: PASSWORD } });
  fireEvent.click(screen.getByTestId("login-submit-button"));
}

async function typeCode(code: string) {
  const found = await screen.findByTestId("login-totp-input");
  const field = found instanceof HTMLInputElement ? found : found.querySelector("input");
  if (!field) throw new Error("the OTP field should render an input");
  fireEvent.change(field, { target: { value: code } });
}

afterEach(() => {
  vi.unstubAllGlobals();
});

beforeEach(() => {
  vi.spyOn(console, "error").mockImplementation(() => {});
});

it("asks for a code instead of signing in when the password is accepted", async () => {
  mount(routeFetch());
  await submitPassword();

  expect(await screen.findByTestId("login-totp-input")).toBeInTheDocument();
  expect(screen.queryByTestId("login-password-input")).not.toBeInTheDocument();
  expect(screen.queryByText("Private portfolio")).not.toBeInTheDocument();
});

it("completes the sign-in once a valid code is entered", async () => {
  mount(routeFetch());
  await submitPassword();
  await typeCode("123456");

  expect(await screen.findByText("Private portfolio")).toBeInTheDocument();
});

it("keeps the user on the code step when the code is wrong", async () => {
  mount(
    routeFetch({
      totp: () => Response.json({ code: 401, message: "That code is not valid" }, { status: 401 }),
    }),
  );
  await submitPassword();
  await typeCode("000000");

  expect(await screen.findByRole("alert")).toHaveTextContent("That code is not valid");
  expect(screen.getByTestId("login-totp-input")).toBeInTheDocument();
  expect(screen.queryByTestId("login-password-input")).not.toBeInTheDocument();
});

it("returns to the password step when the pending attempt expired", async () => {
  mount(
    routeFetch({
      totp: () =>
        Response.json(
          { code: 400, message: "This sign-in attempt expired. Please try again." },
          { status: 400 },
        ),
    }),
  );
  await submitPassword();
  await typeCode("123456");

  expect(await screen.findByTestId("login-password-input")).toBeInTheDocument();
  expect(screen.getByRole("alert")).toHaveTextContent("expired");
});

it("returns to the password step when the code is refused too often", async () => {
  mount(
    routeFetch({
      totp: () =>
        Response.json({ code: 429, message: "Too many incorrect codes." }, { status: 429 }),
    }),
  );
  await submitPassword();
  await typeCode("000000");

  expect(await screen.findByRole("alert")).toHaveTextContent("Too many incorrect codes.");
  expect(screen.getByTestId("login-totp-input")).toBeInTheDocument();
});

it("lets the user go back to the password step", async () => {
  mount(routeFetch());
  await submitPassword();
  await screen.findByTestId("login-totp-input");

  fireEvent.click(screen.getByTestId("login-totp-back-button"));

  expect(await screen.findByTestId("login-password-input")).toBeInTheDocument();
  expect(screen.queryByTestId("login-totp-input")).not.toBeInTheDocument();
});

it("explains the dead end when no authenticator is enrolled", async () => {
  mount(routeFetch({}, { totpEnrolled: false }));

  expect(await screen.findByTestId("login-totp-not-enrolled")).toHaveTextContent(
    "wealthfolio-server totp enroll",
  );
  expect(screen.queryByTestId("login-password-input")).not.toBeInTheDocument();
});

it("leaves the password form alone when the server does not report enrollment", async () => {
  mount(routeFetch({}, { totpEnrolled: undefined }));

  expect(await screen.findByTestId("login-password-input")).toBeInTheDocument();
  expect(screen.queryByTestId("login-totp-not-enrolled")).not.toBeInTheDocument();
});

it("surfaces a rejected password without asking for a code", async () => {
  mount(
    routeFetch({
      login: () => Response.json({ code: 401, message: "Invalid password" }, { status: 401 }),
    }),
  );
  await submitPassword();

  await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent("Invalid password"));
  expect(screen.queryByTestId("login-totp-input")).not.toBeInTheDocument();
});
