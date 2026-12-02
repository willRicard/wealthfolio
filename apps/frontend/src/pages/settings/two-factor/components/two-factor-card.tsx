import { useState } from "react";
import { useTranslation } from "react-i18next";
import { QRCodeSVG } from "qrcode.react";
import {
  Badge,
  Button,
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
  Icons,
  Skeleton,
} from "@wealthfolio/ui";
import { Alert, AlertDescription } from "@wealthfolio/ui/components/ui/alert";
import { CopyIconButton } from "../../agent-access/components/client-setup";
import { useTotp } from "../hooks/use-totp";
import { EnrollDialog } from "./enroll-dialog";

const QR_SIZE = 144;

function groupSecret(secret: string): string {
  return (secret.match(/.{1,4}/g) ?? []).join(" ");
}

export function TwoFactorCard() {
  const { t } = useTranslation();
  const { configured, enrolled, createdAt, otpauthUri, secret, isLoading } = useTotp();
  const [dialogOpen, setDialogOpen] = useState(false);

  if (isLoading) {
    return <Skeleton className="h-48 w-full" />;
  }

  if (!configured) {
    return (
      <Alert>
        <Icons.InfoCircle className="h-4 w-4" />
        <AlertDescription>{t("settings:two_factor.not_applicable")}</AlertDescription>
      </Alert>
    );
  }

  return (
    <>
      <Card>
        <CardHeader>
          <div className="flex items-start justify-between gap-4">
            <div className="space-y-1">
              <CardTitle className="flex items-center gap-2">
                {t("settings:two_factor.card_title")}
                {enrolled ? (
                  <Badge variant="success">{t("settings:two_factor.status_on")}</Badge>
                ) : (
                  <Badge variant="destructive">{t("settings:two_factor.status_off")}</Badge>
                )}
              </CardTitle>
              <CardDescription>
                {enrolled && createdAt
                  ? t("settings:two_factor.enrolled_on", {
                      date: new Date(createdAt).toLocaleDateString(),
                    })
                  : t("settings:two_factor.card_description")}
              </CardDescription>
            </div>
            <Button
              data-testid="totp-enroll-button"
              variant={enrolled ? "outline" : "default"}
              onClick={() => setDialogOpen(true)}
            >
              {enrolled ? t("settings:two_factor.replace") : t("settings:two_factor.set_up")}
            </Button>
          </div>
        </CardHeader>

        {enrolled && otpauthUri && secret ? (
          <CardContent className="space-y-4">
            <p className="text-muted-foreground text-sm">
              {t("settings:two_factor.add_another_device")}
            </p>
            <div className="flex flex-col items-center gap-4 sm:flex-row sm:items-start">
              <div className="rounded-2xl bg-white p-3 shadow-sm ring-1 ring-black/5">
                <QRCodeSVG value={otpauthUri} size={QR_SIZE} level="M" marginSize={0} />
              </div>
              <div className="w-full space-y-1">
                <p className="text-muted-foreground text-xs">
                  {t("settings:two_factor.manual_secret")}
                </p>
                <div className="bg-muted flex items-center gap-2 rounded-md p-2">
                  <code className="flex-1 text-xs break-all [direction:ltr]">
                    {groupSecret(secret)}
                  </code>
                  <CopyIconButton value={secret} label={t("settings:two_factor.manual_secret")} />
                </div>
              </div>
            </div>
          </CardContent>
        ) : (
          <CardContent>
            <Alert>
              <Icons.AlertTriangle className="h-4 w-4" />
              <AlertDescription>{t("settings:two_factor.not_enrolled_warning")}</AlertDescription>
            </Alert>
          </CardContent>
        )}
      </Card>

      <EnrollDialog open={dialogOpen} onOpenChange={setDialogOpen} replacing={enrolled} />
    </>
  );
}
