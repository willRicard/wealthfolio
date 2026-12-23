import { fireEvent, render, screen } from "@/test/render";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import SpendingTabContent from "./spending-tab-content";

const { cashActivitiesQuery, reportQuery } = vi.hoisted(() => ({
  cashActivitiesQuery: vi.fn(),
  reportQuery: vi.fn(),
}));

vi.mock("@/lib/settings-provider", () => ({
  useSettingsContext: () => ({ settings: { baseCurrency: "USD", timezone: "UTC" } }),
}));
vi.mock("@/hooks/use-balance-privacy", () => ({
  useBalancePrivacy: () => ({ isBalanceHidden: false }),
}));
vi.mock("@/hooks/use-accounts", () => ({ useAccounts: () => ({ accounts: [] }) }));
vi.mock("@/hooks/use-taxonomies", () => ({ useTaxonomy: () => ({}) }));
vi.mock("../hooks/use-spending-settings", () => ({
  useSpendingSettings: () => ({ accountIds: ["cash"], excludedCategoryIds: [], isLoading: false }),
}));
vi.mock("../hooks/use-spending-report", () => ({
  useSpendingReport: (request: unknown, enabled: boolean, currency: string) => {
    reportQuery(request, enabled, currency);
    return {};
  },
}));
vi.mock("../hooks/use-cash-activities", () => ({
  useCashActivities: (filter: unknown, currency: string, enabled?: boolean) => {
    cashActivitiesQuery(filter, currency, enabled);
    return {};
  },
  useToReviewCount: () => ({}),
}));
vi.mock("../hooks/use-budget", () => ({ useBudget: () => ({}) }));
vi.mock("../hooks/use-categorization-rules", () => ({ useCategorizationRules: () => ({}) }));
vi.mock("@/pages/dashboard/balance", () => ({ default: () => null }));
vi.mock("./budget-line-chart-card", () => ({ BudgetLineChartCard: () => null }));
vi.mock("./events-card", () => ({ EventsCard: () => null }));
vi.mock("./spending-accounts", () => ({ SpendingAccounts: () => null }));
vi.mock("recharts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("recharts")>()),
  ResponsiveContainer: () => null,
}));

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("Spending tab period comparisons", () => {
  it.each([
    ["2026-09-29T12:00:00Z", "2026-08-29"],
    ["2026-09-30T12:00:00Z", "2026-08-31"],
    ["2024-02-29T12:00:00Z", "2024-01-31"],
    ["2026-03-31T12:00:00Z", "2026-02-28"],
  ])("compares MTD at %s with the matching prior month through %s", (now, priorEnd) => {
    vi.setSystemTime(new Date(now));
    localStorage.setItem("dashboard-period", JSON.stringify({ kind: "spending", code: "MTD" }));
    render(
      <MemoryRouter>
        <SpendingTabContent />
      </MemoryRouter>,
    );

    expect(reportQuery).toHaveBeenCalledWith(
      {
        startDate: `${priorEnd.slice(0, 7)}-01T00:00:00.000Z`,
        endDate: `${priorEnd}T23:59:59.999Z`,
      },
      true,
      "USD",
    );
  });

  it.each([
    { kind: "spending", code: "YTD" },
    { kind: "month", monthKey: "2025-02" },
    { kind: "range", from: "2025-03-08", to: "2025-03-10" },
  ])("links to insights without overriding the shared $kind selection", (pick) => {
    vi.setSystemTime(new Date("2026-09-29T12:00:00Z"));
    localStorage.setItem("dashboard-period", JSON.stringify(pick));
    render(
      <MemoryRouter>
        <SpendingTabContent />
      </MemoryRouter>,
    );

    const insightLinks = screen
      .getAllByRole("link")
      .filter((link) => link.getAttribute("href")?.startsWith("/insights?tab=spending"));
    expect(insightLinks.length).toBeGreaterThan(0);
    for (const link of insightLinks) {
      const url = new URL(link.getAttribute("href")!, "http://localhost");
      expect([...url.searchParams.keys()]).toEqual(["tab", "stage"]);
    }
    expect(JSON.parse(localStorage.getItem("dashboard-period")!)).toEqual(pick);
  });

  it.each([
    [{ kind: "spending", code: "MTD" }, "2026-09-01", "2026-09-30"],
    [{ kind: "month", monthKey: "2024-02" }, "2024-02-01", "2024-02-29"],
    [{ kind: "range", from: "2025-02-25", to: "2025-03-10" }, "2025-03-01", "2025-03-31"],
  ])("opens Recent activity for the full month of the $kind selection", (pick, from, to) => {
    vi.setSystemTime(new Date("2026-09-15T12:00:00Z"));
    localStorage.setItem("dashboard-period", JSON.stringify(pick));
    render(
      <MemoryRouter>
        <SpendingTabContent />
      </MemoryRouter>,
    );

    const request = { startDate: `${from}T00:00:00.000Z`, endDate: `${to}T23:59:59.999Z` };
    expect(cashActivitiesQuery).toHaveBeenCalledWith(request, "USD", false);
    fireEvent.click(screen.getByRole("button", { name: "Recent activity" }));
    expect(cashActivitiesQuery).toHaveBeenCalledWith(request, "USD", true);
  });
});
