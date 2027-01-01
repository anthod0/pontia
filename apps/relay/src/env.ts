export interface Env {
  EDGE_ID: string;
  EDGE_VERSION: string;
  EDGE_SERVICE_CREDENTIAL: string;
  E2E_CAPABILITY_VERIFICATION_KEY: string;
  CONTROL_HOSTNAME: string;
  PREVIEW_BASE_HOSTNAME: string;
  DASHBOARD_ORIGIN: string;
  CLOUD_ORIGIN: string;
  CLOUD?: Fetcher;
  DEVICE_TUNNEL: DurableObjectNamespace;
  PREVIEW_VPS_ROUTES: string;
}
export type App = { Bindings: Env; Variables: { deviceId: string; hookId: string } };
