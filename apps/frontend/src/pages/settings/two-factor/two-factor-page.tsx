import { useTranslation } from "react-i18next";
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
  Icons,
  Separator,
} from "@wealthfolio/ui";
import { isTauri } from "@/adapters";
import { SettingsHeader } from "../settings-header";
import { TwoFactorCard } from "./components/two-factor-card";

export default function TwoFactorPage() {
  const { t } = useTranslation();

  return (
    <div className="space-y-6">
      <SettingsHeader
        heading={t("settings:two_factor.page_heading")}
        text={t("settings:two_factor.page_text")}
      />
      <Separator />

      {isTauri ? (
        <Empty>
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <Icons.Smartphone />
            </EmptyMedia>
            <EmptyTitle>{t("settings:two_factor.desktop_unavailable_title")}</EmptyTitle>
            <EmptyDescription>
              {t("settings:two_factor.desktop_unavailable_description")}
            </EmptyDescription>
          </EmptyHeader>
        </Empty>
      ) : (
        <TwoFactorCard />
      )}
    </div>
  );
}
