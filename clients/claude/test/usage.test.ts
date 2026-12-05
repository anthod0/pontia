import assert from "node:assert/strict";
import { test } from "node:test";
import type { AccountInfo } from "@anthropic-ai/claude-agent-sdk";
import { usage } from "../src/usage.js";

const method = "usage_EXPERIMENTAL_MAY_CHANGE_DO_NOT_RELY_ON_THIS_API_YET";
const response = {
  session: {
    total_cost_usd: 1,
    total_api_duration_ms: 0,
    total_duration_ms: 0,
    total_lines_added: 0,
    total_lines_removed: 0,
    model_usage: {},
  },
  subscription_type: "pro",
  behaviors: null,
  rate_limits_available: true,
  rate_limits: { five_hour: { utilization: 12, resets_at: null } },
};

test("queries only plan usage and closes the short-lived query", async () => {
  let closed = false;
  const result = await usage(".", ({ options }) => {
    assert.equal(options?.persistSession, false);
    return {
      close() {
        closed = true;
      },
      async accountInfo() {
        return {};
      },
      async [method](opts) {
        assert.deepEqual(opts, { skipBehaviors: true });
        return response;
      },
    };
  });
  assert.deepEqual(result, {
    subscription_type: "pro",
    rate_limits_available: true,
    rate_limits: response.rate_limits,
  });
  assert.equal(closed, true);
});

test("reports an absent usage method and closes the query", async () => {
  let closed = false;
  const result = await usage(".", () => ({
    async accountInfo() {
      return {};
    },
    close() {
      closed = true;
    },
  }));
  assert.deepEqual(result, { error: "unsupported" });
  assert.equal(closed, true);
});

test("classifies SDK failures without emitting upstream error text", async () => {
  for (const [error, code] of [
    [Object.assign(new Error("private"), { status: 429 }), "rate_limited"],
    [new Error("Request failed with status code 429: private"), "rate_limited"],
    [new Error("API Error: 401: private"), "unauthenticated"],
    [new Error("Not logged in: private"), "unauthenticated"],
    [new Error("failed on line 429: private"), "unavailable"],
  ] as const) {
    let closed = false;
    const result = await usage(".", () => ({
      close() {
        closed = true;
      },
      async accountInfo() {
        return {};
      },
      async [method]() {
        throw error;
      },
    }));
    assert.deepEqual(result, { error: code });
    assert.equal(closed, true);
  }
});

test("distinguishes signed-out first-party accounts from non-subscription credentials", async () => {
  const accounts: AccountInfo[] = [
    { apiProvider: "firstParty", tokenSource: "none", apiKeySource: "none" },
    { apiProvider: "firstParty", apiKeySource: "ANTHROPIC_API_KEY" },
    { apiProvider: "gateway" },
    { apiProvider: "bedrock" },
    { apiProvider: "vertex" },
  ];
  for (const account of accounts) {
    const result = await usage(".", () => ({
      close() {},
      async accountInfo() {
        return account;
      },
      async [method]() {
        return {
          ...response,
          subscription_type: null,
          rate_limits_available: false,
          rate_limits: null,
        };
      },
    }));
    assert.deepEqual(
      result,
      account === accounts[0]
        ? { error: "unauthenticated" }
        : { rate_limits_available: false, rate_limits: null, subscription_type: null },
    );
  }
});
