import { SSO_REDIRECT_GUARD_STORAGE_KEY, useAuth } from "@/context/auth-context";
import { cancelPasskeyCeremony, supportsPasskeyAutofill } from "@/features/passkeys/api";
import { Alert, AlertDescription } from "@wealthfolio/ui/components/ui/alert";
import {
  ApplicationShell,
  Button,
  Card,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
  Icons,
  Input,
} from "@wealthfolio/ui";
import { InputOTP, InputOTPGroup, InputOTPSlot } from "@wealthfolio/ui/components/ui/input-otp";
import { FormEvent, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

const SSO_LOGIN_URL = "/api/v1/auth/oidc/login";
const TOTP_LENGTH = 6;

/**
 * Arm the one-shot redirect guard before navigating. Returns false when the
 * guard is already armed (a previous attempt has not been confirmed by
 * `/auth/me` yet, or the user logged out) or when sessionStorage cannot hold
 * it — in both cases the automatic redirect must not fire, or a failed
 * callback would bounce through the IdP forever.
 */
function armSsoRedirectGuard(): boolean {
  try {
    const storage = window.sessionStorage;
    if (storage.getItem(SSO_REDIRECT_GUARD_STORAGE_KEY) !== null) return false;
    storage.setItem(SSO_REDIRECT_GUARD_STORAGE_KEY, "1");
    return storage.getItem(SSO_REDIRECT_GUARD_STORAGE_KEY) === "1";
  } catch {
    return false;
  }
}

export function LoginPage() {
  const { t } = useTranslation();
  const {
    login,
    submitTotpCode,
    cancelTotpChallenge,
    loginStep,
    totpEnrolled,
    loginWithPasskey,
    loginLoading,
    loginError,
    clearError,
    requiresPassword,
    oidcEnabled,
    passkeyEnabled,
    statusLoading,
  } = useAuth();
  const [password, setPassword] = useState("");
  const [code, setCode] = useState("");
  const onTotpStep = loginStep === "totp";
  const passwordUnavailable = requiresPassword && totpEnrolled === false;
  const showPasswordForm = requiresPassword && !passwordUnavailable && !onTotpStep;

  useEffect(() => {
    if (!passkeyEnabled || onTotpStep) return;
    let cancelled = false;

    void (async () => {
      if (!(await supportsPasskeyAutofill()) || cancelled) return;
      try {
        await loginWithPasskey({ autofill: true });
      } catch {
        // Nothing to show: the button and the password field both still work.
      }
    })();

    return () => {
      cancelled = true;
      cancelPasskeyCeremony();
    };
  }, [passkeyEnabled, onTotpStep, loginWithPasskey]);

  useEffect(() => {
    if (statusLoading || !oidcEnabled || requiresPassword) return;
    // An explicit callback error must stay visible instead of bouncing back out.
    if (loginError) return;
    if (!armSsoRedirectGuard()) return;
    // replace() keeps the transient login page out of the back-button history.
    window.location.replace(SSO_LOGIN_URL);
  }, [statusLoading, oidcEnabled, requiresPassword, loginError]);

  const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!password.trim()) {
      return;
    }
    try {
      await login(password);
      setPassword("");
      setCode("");
    } catch (error) {
      console.error("Login failed", error);
    }
  };

  const handleTotpSubmit = async (value: string) => {
    if (value.length !== TOTP_LENGTH || loginLoading) return;
    try {
      await submitTotpCode(value);
      setCode("");
    } catch (error) {
      setCode("");
      console.error("Two-factor verification failed", error);
    }
  };

  const handlePasskey = async () => {
    try {
      await loginWithPasskey();
    } catch (error) {
      console.error("Passkey sign-in failed", error);
    }
  };

  return (
    <ApplicationShell className="fixed inset-0 flex items-center justify-center p-6">
      <div className="w-full max-w-md -translate-y-[5vh]">
        <Card className="w-full border-none bg-transparent shadow-none">
          <CardHeader className="space-y-4 text-center">
            <div className="flex justify-center">
              <img
                src="/logo-vantage.png"
                alt={t("auth:login.logoAlt")}
                className="h-16 w-16 sm:h-20 sm:w-20"
              />
            </div>
            <div className="space-y-2">
              <CardTitle>Wealthfolio</CardTitle>
              <CardDescription>{t("auth:login.description")}</CardDescription>
            </div>
          </CardHeader>
          <CardContent>
            <div className="space-y-6">
              {onTotpStep ? (
                <form
                  className="space-y-8"
                  onSubmit={(event) => {
                    event.preventDefault();
                    void handleTotpSubmit(code);
                  }}
                >
                  <div className="space-y-4">
                    <p className="text-muted-foreground text-center text-sm">
                      {t("auth:login.totp.description")}
                    </p>
                    <div className="flex justify-center">
                      <InputOTP
                        data-testid="login-totp-input"
                        maxLength={TOTP_LENGTH}
                        value={code}
                        autoFocus
                        disabled={loginLoading}
                        onChange={(value) => {
                          if (loginError) clearError();
                          setCode(value);
                        }}
                        onComplete={(value) => void handleTotpSubmit(value)}
                      >
                        <InputOTPGroup>
                          {Array.from({ length: TOTP_LENGTH }, (_, index) => (
                            <InputOTPSlot key={index} index={index} />
                          ))}
                        </InputOTPGroup>
                      </InputOTP>
                    </div>
                    {loginError ? (
                      <p className="text-destructive text-center text-sm" role="alert">
                        {loginError}
                      </p>
                    ) : null}
                  </div>

                  <div className="space-y-2">
                    <Button
                      data-testid="login-totp-submit-button"
                      type="submit"
                      className="w-full"
                      disabled={loginLoading || code.length !== TOTP_LENGTH}
                    >
                      {loginLoading ? t("auth:login.totp.verifying") : t("auth:login.totp.verify")}
                    </Button>
                    <Button
                      data-testid="login-totp-back-button"
                      type="button"
                      variant="ghost"
                      className="w-full"
                      disabled={loginLoading}
                      onClick={() => {
                        setCode("");
                        cancelTotpChallenge();
                      }}
                    >
                      {t("auth:login.totp.back")}
                    </Button>
                  </div>
                </form>
              ) : null}

              {passwordUnavailable ? (
                <Alert data-testid="login-totp-not-enrolled">
                  <Icons.AlertTriangle className="h-4 w-4" />
                  <AlertDescription>
                    {t("auth:login.totp.notEnrolled")}
                    <code className="bg-muted mt-2 block rounded p-2 text-xs [direction:ltr]">
                      wealthfolio-server totp enroll
                    </code>
                  </AlertDescription>
                </Alert>
              ) : null}

              {showPasswordForm ? (
                <form className="space-y-8" onSubmit={handleSubmit}>
                  <div className="space-y-2">
                    <Input
                      data-testid="login-password-input"
                      id="password"
                      type="password"
                      value={password}
                      autoComplete={
                        passkeyEnabled ? "current-password webauthn" : "current-password"
                      }
                      onChange={(event) => {
                        if (loginError) {
                          clearError();
                        }
                        setPassword(event.target.value);
                      }}
                      disabled={loginLoading}
                      required
                      placeholder={t("auth:login.passwordPlaceholder")}
                      className="h-12 rounded-full shadow-none"
                    />
                    {loginError ? (
                      <p className="text-destructive text-sm" role="alert">
                        {loginError}
                      </p>
                    ) : null}
                  </div>

                  <Button
                    data-testid="login-submit-button"
                    type="submit"
                    className="w-full"
                    disabled={loginLoading}
                  >
                    {loginLoading ? t("auth:login.signingIn") : t("auth:login.signIn")}
                  </Button>
                </form>
              ) : null}

              {!onTotpStep && requiresPassword && (passkeyEnabled || oidcEnabled) ? (
                <div className="flex items-center gap-3">
                  <span className="bg-border h-px flex-1" />
                  <span className="text-muted-foreground text-xs">{t("auth:login.or")}</span>
                  <span className="bg-border h-px flex-1" />
                </div>
              ) : null}

              {passkeyEnabled && !onTotpStep ? (
                <Button
                  data-testid="login-passkey-button"
                  type="button"
                  variant={requiresPassword ? "outline" : "default"}
                  className="w-full"
                  disabled={loginLoading}
                  onClick={handlePasskey}
                >
                  <Icons.ShieldCheck className="me-2 h-4 w-4" />
                  {t("auth:login.signInWithPasskey")}
                </Button>
              ) : null}

              {oidcEnabled && !onTotpStep ? (
                <div className="space-y-2">
                  <Button
                    type="button"
                    variant={requiresPassword ? "outline" : "default"}
                    className="w-full"
                    onClick={() => {
                      // Deliberate click: navigates regardless of the guard, which
                      // only `/auth/me` confirming a session may clear.
                      window.location.href = SSO_LOGIN_URL;
                    }}
                  >
                    {t("auth:login.signInWithSso")}
                  </Button>
                  {!requiresPassword && loginError ? (
                    <p className="text-destructive text-center text-sm" role="alert">
                      {loginError}
                    </p>
                  ) : null}
                </div>
              ) : null}
            </div>
          </CardContent>
          <CardFooter className="text-muted-foreground flex flex-col gap-2 text-center text-xs"></CardFooter>
        </Card>
      </div>
    </ApplicationShell>
  );
}
