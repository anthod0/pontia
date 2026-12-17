import type { Translator } from "$lib/i18n";
import type { Trigger } from "../../api/triggers";
import { scenarios } from "./github";
import { presets, duration } from "./model";

export type Kind = Trigger["source_kind"];
export const sources = [
  {
    name: "webhook",
    kind: "webhook",
    category: null,
    method: null,
    localKeywords: "trigger.webhookKeywords",
    title: "trigger.generic",
    hint: "hook.hint",
    keywords: "http hmac callback custom standard 回调 推送 自定义",
  },
  {
    name: "github",
    kind: "github",
    category: "codeGroup",
    method: "trigger.githubMethod",
    localKeywords: null,
    title: "github.name",
    hint: "github.hint",
    keywords: "git issue pr pull request release actions ci workflow push 仓库 部署",
  },
  {
    name: "x_stream",
    kind: "x_stream",
    category: "socialGroup",
    method: "trigger.xMethod",
    localKeywords: null,
    title: "trigger.xName",
    hint: "trigger.xHint",
    keywords: "twitter tweet posts",
  },
  {
    name: "load",
    kind: "system_load",
    category: "deviceGroup",
    method: "trigger.local",
    localKeywords: "trigger.loadKeywords",
    title: "trigger.load",
    hint: "trigger.loadHint",
    keywords: "cpu memory disk load alert threshold 内存 磁盘 告警 阈值",
  },
] as const;
export function sourceFor(kind: Kind, t: Translator) {
  const entry = sources.find((s) => s.kind === kind)!;
  return {
    ...entry,
    title: t(entry.title),
    hint: t(entry.hint),
    method: entry.method ? t(entry.method) : "HMAC-SHA256 · Standard Webhooks",
    keywords: [entry.keywords, entry.localKeywords ? t(entry.localKeywords) : ""].join(" "),
  };
}

export const failureConclusions = ["failure", "timed_out"];
export function recipes(t: Translator) {
  return [
    ...Object.entries(scenarios).map(([event, action]) => ({
      kind: "github" as const,
      title: t(`github.${event as keyof typeof scenarios}`),
      condition: [event, action, ...(event === "workflow_run" ? failureConclusions : [])].join(
        " · ",
      ),
      config: {
        events: [event],
        filters: {
          actions: [action],
          conclusions: event === "workflow_run" ? [...failureConclusions] : undefined,
        },
      },
    })),
    ...presets.map((p) => ({
      kind: "system_load" as const,
      title: t(`trigger.${p.name}`),
      condition: `${t(`trigger.${p.metric}`)} ≥ ${p.threshold}% · ${duration(p.sustain, t)}`,
      preset: p.name,
    })),
  ];
}
