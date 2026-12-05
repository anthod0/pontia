export type Provider = "google" | "github";

export interface AccountProfile {
  provider: Provider;
  providerSubject: string;
  email: string | null;
  emailVerified: boolean;
  displayName: string | null;
  avatarUrl: string | null;
}
