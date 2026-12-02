import i18n from "i18next";
import { confirmTotpEnrollment, fetchTotpStatus, startTotpEnrollment } from "@/features/totp/api";
import { QueryKeys } from "@/lib/query-keys";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "@wealthfolio/ui/components/ui/use-toast";

function reportFailure(titleKey: string, error: unknown) {
  toast({
    title: i18n.t(titleKey),
    description: error instanceof Error ? error.message : String(error),
    variant: "destructive",
  });
}

export function useTotp() {
  const queryClient = useQueryClient();
  const invalidate = () => queryClient.invalidateQueries({ queryKey: [QueryKeys.TOTP] });

  const statusQuery = useQuery({
    queryKey: [QueryKeys.TOTP],
    queryFn: fetchTotpStatus,
    gcTime: 0,
  });

  const startMutation = useMutation({
    mutationFn: startTotpEnrollment,
    onError: (error) => reportFailure("settings:two_factor.start_failed", error),
  });

  const confirmMutation = useMutation({
    mutationFn: (code: string) => confirmTotpEnrollment(code),
    onSuccess: async () => {
      await invalidate();
      toast({ title: i18n.t("settings:two_factor.confirm_success"), variant: "success" });
    },
    onError: (error) => reportFailure("settings:two_factor.confirm_failed", error),
  });

  return {
    configured: statusQuery.data?.configured ?? false,
    enrolled: statusQuery.data?.enrolled ?? false,
    createdAt: statusQuery.data?.createdAt ?? null,
    otpauthUri: statusQuery.data?.otpauthUri ?? null,
    secret: statusQuery.data?.secret ?? null,
    isLoading: statusQuery.isLoading,
    startMutation,
    confirmMutation,
  };
}
