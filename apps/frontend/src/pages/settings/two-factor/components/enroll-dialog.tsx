import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { QRCodeSVG } from "qrcode.react";
import {
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Icons,
  Skeleton,
} from "@wealthfolio/ui";
import { Alert, AlertDescription } from "@wealthfolio/ui/components/ui/alert";
import { InputOTP, InputOTPGroup, InputOTPSlot } from "@wealthfolio/ui/components/ui/input-otp";
import { CopyIconButton } from "../../agent-access/components/client-setup";
import { useTotp } from "../hooks/use-totp";

const TOTP_LENGTH = 6;
const QR_SIZE = 176;

function groupSecret(secret: string): string {
  return (secret.match(/.{1,4}/g) ?? []).join(" ");
}

export function EnrollDialog({
  open,
  onOpenChange,
  replacing,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  replacing: boolean;
}) {
  const { t } = useTranslation();
  const { startMutation, confirmMutation } = useTotp();
  const [code, setCode] = useState("");

  const { mutate: start, reset: resetStart, data: enrollment } = startMutation;
  const { reset: resetConfirm } = confirmMutation;

  useEffect(() => {
    if (open) {
      start();
      return;
    }
    setCode("");
    resetStart();
    resetConfirm();
  }, [open, start, resetStart, resetConfirm]);

  const handleConfirm = (value: string) => {
    if (value.length !== TOTP_LENGTH || confirmMutation.isPending) return;
    confirmMutation.mutate(value, {
      onSuccess: () => onOpenChange(false),
      onError: () => setCode(""),
    });
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>
            {replacing
              ? t("settings:two_factor.replace_title")
              : t("settings:two_factor.setup_title")}
          </DialogTitle>
          <DialogDescription>{t("settings:two_factor.setup_description")}</DialogDescription>
        </DialogHeader>

        <div className="space-y-4">
          {replacing ? (
            <Alert>
              <Icons.AlertTriangle className="h-4 w-4" />
              <AlertDescription>{t("settings:two_factor.replace_warning")}</AlertDescription>
            </Alert>
          ) : null}

          <div className="flex justify-center">
            {/* White framing is needed for scan contrast in both themes. */}
            <div className="rounded-2xl bg-white p-3 shadow-sm ring-1 ring-black/5">
              {enrollment ? (
                <QRCodeSVG value={enrollment.otpauthUri} size={QR_SIZE} level="M" marginSize={0} />
              ) : (
                <Skeleton className="h-[176px] w-[176px]" />
              )}
            </div>
          </div>

          <div className="space-y-1">
            <p className="text-muted-foreground text-xs">
              {t("settings:two_factor.manual_secret")}
            </p>
            <div className="bg-muted flex items-center gap-2 rounded-md p-2">
              <code className="flex-1 text-xs break-all [direction:ltr]">
                {enrollment ? groupSecret(enrollment.secret) : "…"}
              </code>
              {enrollment ? (
                <CopyIconButton
                  value={enrollment.secret}
                  label={t("settings:two_factor.manual_secret")}
                />
              ) : null}
            </div>
          </div>

          <div className="space-y-2">
            <p className="text-center text-sm">{t("settings:two_factor.code_label")}</p>
            <div className="flex justify-center">
              <InputOTP
                data-testid="totp-confirm-input"
                maxLength={TOTP_LENGTH}
                value={code}
                disabled={!enrollment || confirmMutation.isPending}
                onChange={setCode}
                onComplete={handleConfirm}
              >
                <InputOTPGroup>
                  {Array.from({ length: TOTP_LENGTH }, (_, index) => (
                    <InputOTPSlot key={index} index={index} />
                  ))}
                </InputOTPGroup>
              </InputOTP>
            </div>
          </div>
        </div>

        <DialogFooter>
          <Button variant="outline" onClick={() => onOpenChange(false)}>
            {t("common:cancel")}
          </Button>
          <Button
            data-testid="totp-confirm-button"
            onClick={() => handleConfirm(code)}
            disabled={!enrollment || code.length !== TOTP_LENGTH || confirmMutation.isPending}
          >
            {confirmMutation.isPending
              ? t("settings:two_factor.confirming")
              : t("settings:two_factor.confirm")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
