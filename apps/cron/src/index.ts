import { cleanupExpiredEdgeTickets, type CleanupLogger, type TicketRepository } from "./cleanup";
import { D1TicketRepository } from "./d1-ticket-repository";
import { cleanupCoworkStorage } from "./cowork-storage";

export interface Env {
  DB: D1Database;
  COWORK_FILES: R2Bucket;
}

type ScheduledDependencies = {
  now(): Date;
  cleanupStorage: typeof cleanupCoworkStorage;
  repository(env: Env): TicketRepository;
  logger: CleanupLogger;
};

const consoleLogger: CleanupLogger = {
  info: (value) => console.info(value),
  error: (value) => console.error(value),
};

const defaultDependencies: ScheduledDependencies = {
  now: () => new Date(),
  cleanupStorage: cleanupCoworkStorage,
  repository: (env) => new D1TicketRepository(env.DB),
  logger: consoleLogger,
};

export function createScheduledHandler(dependencies: ScheduledDependencies) {
  return async (_controller: ScheduledController, env: Env) => {
    const now = dependencies.now();
    await Promise.all([
      cleanupExpiredEdgeTickets(now, dependencies.repository(env), dependencies.logger),
      dependencies.cleanupStorage(now, env),
    ]);
  };
}

export default {
  scheduled: createScheduledHandler(defaultDependencies),
} satisfies ExportedHandler<Env>;
