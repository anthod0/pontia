import { expect, test } from "bun:test";
import {
  logDeploymentEvent,
  type DeploymentLogger,
} from "../src/lib/server/deployment-observability";

test("deployment logging cannot replace the operation result", () => {
  const logger = {
    info() {
      throw new Error("logger unavailable");
    },
    warn() {
      throw new Error("logger unavailable");
    },
    error() {
      throw new Error("logger unavailable");
    },
  } satisfies DeploymentLogger;

  expect(() =>
    logDeploymentEvent("error", { event: "edge_enrollment_failed" }, logger),
  ).not.toThrow();
});
