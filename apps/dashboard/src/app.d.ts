declare namespace App {
  interface PageState {
    triggerOrigin?: import("./api/types").McpNotifyTarget;
    profileDraft?: import("./pages/agentProfiles/form").AgentProfileDraft;
    /** Set on the history entry the side panel overlay added. */
    sidePanel?: boolean;
    /** The device switcher carried the previous URL query and fragment into this entry. */
    deviceSwitch?: boolean;
    mobileBack?: boolean;
    mobileLayer?: string;
  }
}
