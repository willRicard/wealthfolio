import { fireEvent, render, screen } from "@/test/render";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";
import { FormattingProvider } from "@wealthfolio/ui";
import { RecentActivityCard } from "./recent-activity-card";
import type { CashActivity } from "../types/cash-activity";
import type { CategoryMetaMap } from "./category-chips";

const { monthQuery } = vi.hoisted(() => ({ monthQuery: vi.fn() }));
vi.mock("../hooks/use-cash-activities", () => ({
  useCashActivities: (filter: unknown, currency: string, enabled: boolean) =>
    monthQuery(filter, currency, enabled) ?? {},
}));

function renderRecentActivityCard(
  activities: CashActivity[] = [],
  categoriesMeta: CategoryMetaMap = new Map(),
  timezone?: string,
) {
  return render(
    <MemoryRouter>
      <FormattingProvider locale="en-US" timezone={timezone}>
        <RecentActivityCard
          activities={activities}
          categoriesMeta={categoriesMeta}
          monthRequest={{ startDate: "2026-08-01", endDate: "2026-08-31" }}
          baseCurrency="USD"
        />
      </FormattingProvider>
    </MemoryRouter>,
  );
}

describe("RecentActivityCard", () => {
  it("shows the standard empty state without a setup link", () => {
    renderRecentActivityCard();

    expect(screen.getByText("No recent activity.")).toBeInTheDocument();
    expect(screen.queryByText("No spending accounts selected.")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("link", { name: "Open spending settings →" }),
    ).not.toBeInTheDocument();
  });

  it("formats converted amounts in the application base currency", () => {
    renderRecentActivityCard([
      {
        id: "activity-1",
        accountId: "account-1",
        activityType: "WITHDRAWAL",
        activityDate: "2026-08-07T00:00:00.000Z",
        amount: "100",
        currency: "JPY",
        baseAmount: "0.67",
        baseCurrency: "USD",
        cashFlowBucket: "spending",
        netAmount: -100,
        assignments: [],
        splits: [],
        notes: "Lunch",
        status: "POSTED",
        isUserModified: false,
        needsReview: false,
        createdAt: "2026-08-07T00:00:00.000Z",
        updatedAt: "2026-08-07T00:00:00.000Z",
      },
    ]);

    expect(screen.getByText("$0.67")).toBeInTheDocument();
  });

  it("falls back to the native currency when conversion is unavailable", () => {
    renderRecentActivityCard([
      {
        id: "activity-1",
        accountId: "account-1",
        activityType: "WITHDRAWAL",
        activityDate: "2026-08-07T00:00:00.000Z",
        amount: "100",
        currency: "JPY",
        cashFlowBucket: "spending",
        netAmount: -100,
        assignments: [],
        splits: [],
        notes: "Lunch",
        status: "POSTED",
        isUserModified: false,
        needsReview: false,
        createdAt: "2026-08-07T00:00:00.000Z",
        updatedAt: "2026-08-07T00:00:00.000Z",
      },
    ]);

    expect(screen.getByText("¥100")).toBeInTheDocument();
  });

  it("groups activity dates in the configured timezone", () => {
    renderRecentActivityCard(
      [
        {
          id: "activity-1",
          accountId: "account-1",
          activityType: "WITHDRAWAL",
          activityDate: "2020-08-07T02:00:00.000Z",
          amount: "10",
          currency: "USD",
          cashFlowBucket: "spending",
          netAmount: -10,
          assignments: [],
          splits: [],
          notes: "Late dinner",
          status: "POSTED",
          isUserModified: false,
          needsReview: false,
          createdAt: "2020-08-07T02:00:00.000Z",
          updatedAt: "2020-08-07T02:00:00.000Z",
        },
      ],
      new Map(),
      "America/Toronto",
    );

    expect(screen.getByText("Thu, Aug 6")).toBeInTheDocument();
    expect(screen.queryByText("Fri, Aug 7")).not.toBeInTheDocument();
  });

  it("uses the assignments included in the cash activity for its category badge", () => {
    const categoriesMeta: CategoryMetaMap = new Map([
      [
        "food",
        {
          name: "Food",
          color: "#22C55E",
          icon: null,
          parentId: null,
        },
      ],
    ]);

    renderRecentActivityCard(
      [
        {
          id: "activity-1",
          accountId: "account-1",
          activityType: "WITHDRAWAL",
          activityDate: "2026-08-07T00:00:00.000Z",
          amount: "100",
          currency: "JPY",
          baseAmount: "0.67",
          baseCurrency: "USD",
          cashFlowBucket: "spending",
          netAmount: -100,
          assignments: [
            {
              id: "assignment-1",
              activityId: "activity-1",
              taxonomyId: "spending_categories",
              categoryId: "food",
              weight: 1,
              source: "manual",
              createdAt: "2026-08-07T00:00:00.000Z",
              updatedAt: "2026-08-07T00:00:00.000Z",
            },
          ],
          splits: [],
          notes: "Lunch",
          status: "POSTED",
          isUserModified: false,
          needsReview: false,
          createdAt: "2026-08-07T00:00:00.000Z",
          updatedAt: "2026-08-07T00:00:00.000Z",
        },
      ],
      categoriesMeta,
    );

    expect(screen.getByText("Food")).toBeInTheDocument();
  });

  it("shows each split category instead of Uncategorized", () => {
    const categoriesMeta: CategoryMetaMap = new Map([
      ["food", { name: "Food", color: "#22C55E", icon: null, parentId: null }],
      ["groceries", { name: "Groceries", color: null, icon: null, parentId: "food" }],
      ["dining", { name: "Dining", color: null, icon: null, parentId: "food" }],
    ]);
    const date = "2026-08-07T00:00:00.000Z";
    renderRecentActivityCard(
      [
        {
          id: "activity-1",
          accountId: "account-1",
          activityType: "WITHDRAWAL",
          activityDate: date,
          amount: "100",
          currency: "USD",
          cashFlowBucket: "spending",
          netAmount: -100,
          assignments: [],
          splits: [
            {
              id: "split-1",
              activityId: "activity-1",
              taxonomyId: "spending_categories",
              categoryId: "groceries",
              amount: "60",
              sortOrder: 0,
              createdAt: date,
              updatedAt: date,
            },
            {
              id: "split-2",
              activityId: "activity-1",
              taxonomyId: "spending_categories",
              categoryId: "dining",
              amount: "40",
              sortOrder: 1,
              createdAt: date,
              updatedAt: date,
            },
          ],
          notes: "Lunch and groceries",
          status: "POSTED",
          isUserModified: false,
          needsReview: false,
          createdAt: date,
          updatedAt: date,
        },
      ],
      categoriesMeta,
    );

    expect(screen.getByText("Groceries")).toBeInTheDocument();
    expect(screen.getByText("Dining")).toBeInTheDocument();
    expect(screen.queryByText("Uncategorized")).not.toBeInTheDocument();
  });

  it("labels each activity with its own currency, not the base currency", () => {
    const activity: CashActivity = {
      id: "1",
      accountId: "acc-1",
      activityDate: new Date().toISOString().slice(0, 10),
      activityType: "WITHDRAWAL",
      amount: "100",
      currency: "EUR",
      notes: "Coffee",
      cashFlowBucket: "spending",
      assignments: [],
      splits: [],
      netAmount: -100,
      status: "POSTED",
      isUserModified: false,
      needsReview: false,
      createdAt: "2026-08-07T00:00:00.000Z",
      updatedAt: "2026-08-07T00:00:00.000Z",
    };

    renderRecentActivityCard([activity]);

    const row = screen.getByText("Coffee").closest("a");
    expect(row).toBeInTheDocument();
    expect(row?.textContent).toContain("€");
    expect(row?.textContent).not.toContain("$");
  });

  it("shows all month rows when expanded and restores the ten-row preview when collapsed", () => {
    const activities = Array.from({ length: 12 }, (_, index): CashActivity => {
      const date = `2026-08-${String(index + 1).padStart(2, "0")}T12:00:00Z`;
      return {
        id: `transaction-${index}`,
        accountId: "cash",
        activityType: "WITHDRAWAL",
        activityDate: date,
        amount: "10",
        currency: "USD",
        cashFlowBucket: "spending",
        netAmount: -10,
        assignments: [],
        splits: [],
        notes: `Transaction ${index + 1}`,
        status: "POSTED",
        isUserModified: false,
        needsReview: false,
        createdAt: date,
        updatedAt: date,
      };
    });
    monthQuery.mockImplementation((_filter, _currency, enabled) => ({
      data: enabled ? activities : undefined,
    }));
    renderRecentActivityCard(activities.slice(1));

    const toggle = screen.getByRole("button", { name: "Recent activity" });
    expect(screen.queryByText("Transaction 1")).not.toBeInTheDocument();
    expect(screen.queryByText("Transaction 2")).not.toBeInTheDocument();
    fireEvent.click(toggle);
    expect(screen.getByText("Transaction 1")).toBeInTheDocument();
    expect(screen.getByText("Transaction 2")).toBeInTheDocument();
    expect(toggle).toHaveAttribute("aria-expanded", "true");
    fireEvent.click(toggle);
    expect(screen.queryByText("Transaction 1")).not.toBeInTheDocument();
    expect(screen.queryByText("Transaction 2")).not.toBeInTheDocument();
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    monthQuery.mockReset();
  });

  it("shows the statement text, a changed note under it, and a repeated note once", () => {
    const base = {
      accountId: "acc-1",
      activityDate: new Date().toISOString().slice(0, 10),
      activityType: "WITHDRAWAL",
      amount: "10",
      currency: "EUR",
      assignments: [],
      splits: [],
    };
    renderRecentActivityCard([
      { ...base, id: "1", description: "CARD TESCO 3021", notes: "Weekly shop" },
      { ...base, id: "2", description: "CARD PRET 1001", notes: "CARD PRET 1001" },
    ] as unknown as CashActivity[]);

    expect(screen.getByText("CARD TESCO 3021")).toBeInTheDocument();
    expect(screen.getByText("Weekly shop")).toBeInTheDocument();
    expect(screen.getAllByText("CARD PRET 1001")).toHaveLength(1);
  });

  it("titles a row with its payee and links to that payee's transactions", () => {
    const base = {
      accountId: "acc-1",
      activityDate: new Date().toISOString().slice(0, 10),
      activityType: "WITHDRAWAL",
      amount: "10",
      currency: "EUR",
      assignments: [],
      splits: [],
      description: "CARD PRET 1001",
    };
    renderRecentActivityCard([
      { ...base, id: "1", notes: "Lunch", payee: { id: "p-1", name: "Pret" } },
      // Its payee was deleted, so only the statement's text is left.
      { ...base, id: "2", description: "CARD TESCO", importedPayee: "TESCO*1" },
    ] as unknown as CashActivity[]);

    const row = screen.getByText("Pret").closest("a");
    expect(row).toHaveAttribute("href", "/activities?tab=spending&payees=p-1");
    expect(screen.getByText("CARD PRET 1001 · Lunch")).toBeInTheDocument();
    expect(screen.getByText("CARD TESCO").closest("a")).toHaveAttribute(
      "href",
      "/activities?tab=spending&q=CARD%20TESCO",
    );
    expect(screen.queryByText("TESCO*1")).not.toBeInTheDocument();
  });

  it("links to what needs review only when something does", () => {
    const href = "/activities?tab=spending&status=to_review&from=2026-11-01&to=2026-11-30";
    const renderCard = (toReviewCount: number) =>
      render(
        <MemoryRouter>
          <RecentActivityCard
            activities={[]}
            categoriesMeta={new Map()}
            monthRequest={{ startDate: "2026-11-01", endDate: "2026-11-30" }}
            baseCurrency="USD"
            toReviewCount={toReviewCount}
            toReviewHref={href}
          />
        </MemoryRouter>,
      );
    renderCard(2);
    expect(screen.getByRole("link", { name: "2 to review →" })).toHaveAttribute("href", href);
    renderCard(0);
    expect(screen.getByRole("link", { name: "View all →" })).toHaveAttribute(
      "href",
      "/activities?tab=spending",
    );
  });
});
