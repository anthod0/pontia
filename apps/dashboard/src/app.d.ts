declare namespace App {
  interface PageState {
    profileDraft?: import("./pages/agentProfiles/form").AgentProfileDraft;
    /** Set on the history entry the side panel overlay added. */
    sidePanel?: boolean;
    /** The device switcher carried the previous URL query and fragment into this entry. */
    deviceSwitch?: boolean;
    mcpSignedIn?: boolean;
    mobileBack?: boolean;
    mobileLayer?: string;
  }
}
