// The old department server's screens are shown only where its address is already set. Everybody
// else is led to "Connect to a company", which the Mac app offers.
import { can } from "../native.ts";
import type { EnterpriseStatus } from "./api/client";

export const hasDepartmentServer = (enterprise: EnterpriseStatus | null | undefined): boolean =>
  Boolean(enterprise?.connected || enterprise?.serverUrl);

export const canConnectCompany = (): boolean => can("companies");

export const connectCompany = (): void => void window.dispatchEvent(new Event("mercury:connect-company"));
