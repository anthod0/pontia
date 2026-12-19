import type { Translator } from "$lib/i18n";
import type { Trigger } from "../../api/triggers";

export type Kind = Trigger["source_kind"];
const catalog = {
  webhook: {
    name: "webhook",
    kind: "webhook",
    category: null,
    method: null,
    localKeywords: "trigger.webhookKeywords",
    title: "trigger.generic",
    hint: "hook.hint",
    keywords: "http hmac callback custom standard 回调 推送 自定义",
  },
  paddle: {
    name: "paddle",
    kind: "paddle",
    category: "paymentsGroup",
    method: "trigger.paddleMethod",
    localKeywords: null,
    title: "trigger.paddleName",
    hint: "trigger.paddleHint",
    keywords: "payments subscriptions billing webhook transactions 支付 訂閱 订阅 決済",
  },
  shopify: {
    name: "shopify",
    kind: "shopify",
    category: "commerceGroup",
    method: "trigger.shopifyMethod",
    localKeywords: null,
    title: "trigger.shopifyName",
    hint: "trigger.shopifyHint",
    keywords: "store orders products webhook ecommerce 店铺 订单 商品 注文",
  },
  github: {
    name: "github",
    kind: "github",
    category: "codeGroup",
    method: "trigger.githubMethod",
    localKeywords: null,
    title: "github.name",
    hint: "github.hint",
    keywords: "git issue pr pull request release actions ci workflow push 仓库 部署",
  },
  stripe: {
    name: "stripe",
    kind: "stripe",
    category: "paymentsGroup",
    method: "stripe.method",
    localKeywords: null,
    title: "stripe.name",
    hint: "stripe.hint",
    keywords: "payments invoices subscriptions checkout billing webhook 決済 支付 订阅",
  },
  linear: {
    name: "linear",
    kind: "linear",
    category: "codeGroup",
    method: "trigger.linearMethod",
    localKeywords: null,
    title: "trigger.linearName",
    hint: "trigger.linearHint",
    keywords: "issue comment project webhook 任务 评论 项目",
  },
  x_stream: {
    name: "x_stream",
    kind: "x_stream",
    category: "socialGroup",
    method: "trigger.xMethod",
    localKeywords: null,
    title: "trigger.xName",
    hint: "trigger.xHint",
    keywords: "twitter tweet posts",
  },
  system_load: {
    name: "load",
    kind: "system_load",
    category: "deviceGroup",
    method: "trigger.local",
    localKeywords: "trigger.loadKeywords",
    title: "trigger.load",
    hint: "trigger.loadHint",
    keywords: "cpu memory disk load alert threshold 内存 磁盘 告警 阈值",
  },
} as const satisfies { [K in Kind]: { kind: K } & Record<string, unknown> };
export const sources = [
  catalog.system_load,
  catalog.webhook,
  catalog.github,
  catalog.stripe,
  catalog.linear,
  catalog.paddle,
  catalog.shopify,
  catalog.x_stream,
];
export function sourceFor(kind: Kind, t: Translator) {
  const entry = catalog[kind];
  return {
    ...entry,
    title: t(entry.title),
    hint: t(entry.hint),
    method: entry.method ? t(entry.method) : "HMAC-SHA256 · Standard Webhooks",
    keywords: [entry.keywords, entry.localKeywords ? t(entry.localKeywords) : ""].join(" "),
  };
}
