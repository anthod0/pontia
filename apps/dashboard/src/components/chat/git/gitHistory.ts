import type { GitCommitRef } from "../../../api/types";
import type { Locale, Translator } from "$lib/i18n";

const rank = { head: 0, branch: 1, remote: 2, tag: 3 };

const authorGraphemes = new Intl.Segmenter();

export function shortAuthor(name: string) {
  return Array.from(authorGraphemes.segment(name), ({ segment }) => segment)
    .slice(0, 2)
    .join("");
}

export function groupRefs(refs: GitCommitRef[]) {
  const sorted = refs.toSorted((a, b) => rank[a.kind] - rank[b.kind]);
  const groups: { ref: GitCommitRef; remotes: string[] }[] = [];
  for (const ref of sorted) {
    const localName = ref.name.slice(ref.name.indexOf("/") + 1);
    const local =
      ref.kind === "remote" &&
      groups.find(
        ({ ref: branch }) =>
          (branch.kind === "head" || branch.kind === "branch") && branch.name === localName,
      );
    if (local) local.remotes.push(ref.name);
    else groups.push({ ref, remotes: [] });
  }
  return groups;
}

export function commitTime(authored: Date, now: Date, locale: Locale, t: Translator) {
  const minutes = Math.floor((now.getTime() - authored.getTime()) / 60_000);
  if (minutes < 1) return t("git.justNow");
  if (minutes < 60) return t("git.commitMinutesAgo", { n: minutes });
  const midnight = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate());
  const days = (midnight(now) - midnight(authored)) / 86_400_000;
  if (!days) return t("git.hoursAgo", { n: Math.floor(minutes / 60) });
  if (days === 1) return t("git.yesterday");
  if (days < 7) return t("git.daysAgo", { n: days });
  return authored.toLocaleDateString(
    locale,
    authored.getFullYear() === now.getFullYear()
      ? { month: "short", day: "numeric" }
      : { year: "numeric", month: "numeric", day: "numeric" },
  );
}
