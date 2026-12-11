import { useMemo, useState } from "react";
import { activityTexts } from "@/lib/activity-utils";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";

import { DashboardCard } from "@/components/dashboard-card";
import { formatZonedDateKey } from "@/features/spending/lib/timezone";
import { cn, formatDateISO } from "@/lib/utils";
import { Icons, PrivacyAmount, useDateFormatting, useLocalizationSettings } from "@wealthfolio/ui";
import { Button } from "@wealthfolio/ui/components/ui/button";
import { Item, ItemActions, ItemContent, ItemTitle } from "@wealthfolio/ui/components/ui/item";

import { useCashActivities } from "../hooks/use-cash-activities";
import type { CashActivity, CashActivityFilter } from "../types/cash-activity";
import {
  getActivitySpendingAmount,
  getEffectiveCashActivityType,
  isCashActivityIncome,
} from "../lib/constants";
import { hasPayee, secondaryTexts } from "../lib/transactions-helpers";
import { CategoryBadge, ReviewPill, type CategoryMetaMap } from "./category-chips";

const SPENDING_TAXONOMY = "spending_categories";

export function RecentActivityCard({
  activities,
  accountTypeById,
  categoriesMeta,
  monthRequest,
  baseCurrency,
  toReviewCount = 0,
  toReviewHref,
}: {
  activities: CashActivity[];
  accountTypeById?: Map<string, string>;
  categoriesMeta: CategoryMetaMap;
  monthRequest: CashActivityFilter;
  baseCurrency: string;
  toReviewCount?: number;
  /** The transactions `toReviewCount` counts. */
  toReviewHref?: string;
}) {
  const formatting = useDateFormatting();
  const { timezone } = useLocalizationSettings();
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState(false);
  const { data: monthActivities, isError } = useCashActivities(
    monthRequest,
    baseCurrency,
    expanded,
  );
  const expandedActivities = expanded ? monthActivities : undefined;
  const recent = useMemo(() => {
    const sorted = (expandedActivities ?? activities)
      .filter((activity) => {
        const accountType = accountTypeById?.get(activity.accountId);
        const activityType = getEffectiveCashActivityType(activity);
        return (
          getActivitySpendingAmount(activity, accountType) !== 0 ||
          isCashActivityIncome(activityType, accountType, activity.subtype)
        );
      })
      .sort((a, b) => b.activityDate.localeCompare(a.activityDate));
    return expandedActivities ? sorted : sorted.slice(0, 10);
  }, [activities, accountTypeById, expandedActivities]);

  const badgesByActivityId = useMemo(() => {
    const out = new Map<
      string,
      { id: string; name: string; color: string | null; icon: string | null }[]
    >();
    recent.forEach((a) => {
      const splitCategoryIds = [
        ...new Set(
          a.splits
            .filter((split) => split.taxonomyId === SPENDING_TAXONOMY)
            .map((split) => split.categoryId),
        ),
      ];
      if (splitCategoryIds.length > 0) {
        out.set(
          a.id,
          splitCategoryIds.flatMap((id) => {
            const meta = categoriesMeta.get(id);
            if (!meta) return [];
            const parent = meta.parentId ? categoriesMeta.get(meta.parentId) : undefined;
            return [
              {
                id,
                name: meta.name,
                color: meta.color ?? parent?.color ?? null,
                icon: meta.icon ?? parent?.icon ?? null,
              },
            ];
          }),
        );
        return;
      }
      const spending = a.assignments.find((x) => x.taxonomyId === SPENDING_TAXONOMY);
      if (!spending) {
        out.set(a.id, []);
        return;
      }
      const meta = categoriesMeta.get(spending.categoryId);
      const topId = meta?.parentId ?? spending.categoryId;
      const top = categoriesMeta.get(topId) ?? meta;
      if (!top) {
        out.set(a.id, []);
        return;
      }
      out.set(a.id, [
        {
          id: topId,
          name: top.name,
          color: top.color,
          icon: meta?.icon ?? top.icon,
        },
      ]);
    });
    return out;
  }, [recent, categoriesMeta]);

  const grouped = useMemo(() => {
    const m = new Map<string, typeof recent>();
    for (const a of recent) {
      const dateKey = formatZonedDateKey(new Date(a.activityDate), timezone);
      const arr = m.get(dateKey) ?? [];
      arr.push(a);
      m.set(dateKey, arr);
    }
    return Array.from(m.entries());
  }, [recent, timezone]);

  const dayLabel = (key: string): string => {
    const today = new Date();
    const todayKey = formatZonedDateKey(today, timezone);
    const yest = new Date(`${todayKey}T12:00:00`);
    yest.setDate(yest.getDate() - 1);
    const yestKey = formatDateISO(yest);
    if (key === todayKey) return t("spending:dashboard.today");
    if (key === yestKey) return t("spending:dashboard.yesterday");
    return formatting.formatCalendarDate(key, {
      weekday: "short",
      month: "short",
      day: "numeric",
    });
  };

  return (
    <DashboardCard
      title={t("spending:dashboard.recentActivity")}
      padded={false}
      className="overflow-hidden"
      action={
        <div className="flex items-center gap-2">
          <Link
            to={toReviewCount > 0 && toReviewHref ? toReviewHref : "/activities?tab=spending"}
            className="text-muted-foreground hover:text-foreground text-xs underline-offset-4 hover:underline"
          >
            {toReviewCount > 0
              ? t("spending:dashboard.reviewCount", { count: toReviewCount })
              : t("spending:dashboard.viewAll")}
          </Link>
          <Button
            type="button"
            variant="ghost"
            size="icon-xs"
            aria-label={t("spending:dashboard.recentActivity")}
            aria-expanded={expanded}
            onClick={() => setExpanded((value) => !value)}
          >
            <Icons.ChevronDown className={cn(expanded && "rotate-180")} />
          </Button>
        </div>
      }
    >
      {expanded && !expandedActivities && (
        <div
          className={isError ? "text-muted-foreground px-4 pt-3 text-center text-xs" : "sr-only"}
          role="status"
        >
          {isError ? t("spending:categorySheet.loadError") : t("common:loading")}
        </div>
      )}
      {recent.length === 0 ? (
        <div className="text-muted-foreground px-4 py-6 text-center text-xs md:px-5">
          {t("spending:dashboard.noRecentActivity")}
        </div>
      ) : (
        grouped.map(([dateKey, items], gi) => (
          <div
            key={dateKey}
            className={cn("px-4 py-3 md:px-5", gi > 0 && "border-border/60 border-t")}
          >
            <div className="text-muted-foreground/70 text-2xs font-semibold tracking-wide uppercase">
              {dayLabel(dateKey)}
            </div>
            {items.map((a) => {
              const texts = activityTexts(a.description, a.notes);
              const payee = hasPayee(a) ? a.payee : null;
              const text = texts.description ?? texts.note ?? "";
              const title = payee?.name ?? text;
              const secondary = secondaryTexts(a, payee);
              const spendingAmount = getActivitySpendingAmount(
                a,
                accountTypeById?.get(a.accountId),
              );
              const isOutflow = spendingAmount > 0;
              const nativeAmount =
                spendingAmount === 0 ? parseFloat(a.amount ?? "0") || 0 : Math.abs(spendingAmount);
              const parsedBaseAmount = parseFloat(a.baseAmount ?? "");
              const hasBaseAmount = Number.isFinite(parsedBaseAmount);
              const amount = hasBaseAmount ? Math.abs(parsedBaseAmount) : nativeAmount;
              const displayCurrency = hasBaseAmount ? (a.baseCurrency ?? a.currency) : a.currency;
              const badges = badgesByActivityId.get(a.id) ?? [];
              const needsReview = a.needsReview || (isOutflow && badges.length === 0);

              return (
                // Single transaction row → activities page filtered to this
                // payee (or status=uncategorized when there's no payee +
                // it's flagged for review). Matches the clickable behavior
                // of every neighboring spending widget (ranked bar rows,
                // treemap cells, budget rings) so this row no longer feels
                // like a dead row sandwiched between live ones. An Item link: its
                // padding and rounded corners carry the hover, and the negative
                // margin keeps the payee under the date.
                <Item
                  key={a.id}
                  size="xs"
                  render={
                    <Link
                      to={
                        payee
                          ? `/activities?tab=spending&payees=${encodeURIComponent(payee.id)}`
                          : text
                            ? `/activities?tab=spending&q=${encodeURIComponent(text)}`
                            : needsReview
                              ? "/activities?tab=spending&status=uncategorized"
                              : "/activities?tab=spending"
                      }
                    />
                  }
                  className="-mx-2 flex-nowrap border-0 px-2 py-1.5"
                >
                  <ItemContent className="min-w-0">
                    <ItemTitle
                      dir="auto"
                      className="text-foreground/90 block w-full truncate text-xs font-medium rtl:text-right"
                    >
                      {title || (
                        <span className="text-muted-foreground italic">
                          {t("spending:dashboard.noPayee")}
                        </span>
                      )}
                    </ItemTitle>
                    {secondary && (
                      <span dir="auto" className="text-muted-foreground text-2xs block truncate">
                        {secondary}
                      </span>
                    )}
                  </ItemContent>
                  <ItemActions className="shrink-0 gap-2.5">
                    {badges.length > 0 ? (
                      <div className="flex flex-wrap justify-end gap-1">
                        {badges.map((badge) => (
                          <CategoryBadge
                            key={badge.id}
                            name={badge.name}
                            color={badge.color}
                            icon={badge.icon}
                          />
                        ))}
                      </div>
                    ) : needsReview ? (
                      <ReviewPill label={t("spending:dashboard.uncategorized")} />
                    ) : null}
                    <div
                      className={cn(
                        "shrink-0 text-xs font-semibold tabular-nums",
                        isOutflow ? "text-foreground" : "text-success",
                      )}
                    >
                      {isOutflow ? "−" : "+"}
                      <PrivacyAmount value={amount} currency={displayCurrency} />
                    </div>
                  </ItemActions>
                </Item>
              );
            })}
          </div>
        ))
      )}
    </DashboardCard>
  );
}
