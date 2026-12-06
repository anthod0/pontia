import { copyText } from "$lib/copyText";
import { toast } from "svelte-sonner";

export function inviteUrl(code: string) {
  return location.origin + "/teams/join/" + code;
}

export async function copyInviteLink(url: string) {
  if (await copyText(url)) toast.success("Copied");
  else toast.error("Could not copy invite link");
}
