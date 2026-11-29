import { cleanupExpiredEdgeTickets, type CleanupLogger, type TicketRepository } from "./cleanup";
import { D1TicketRepository } from "./d1-ticket-repository";

export interface Env {
  DB: D1Database;
}

type ScheduledDependencies = {
  now(): Date;
  repository(env: Env): TicketRepository;
  logger: CleanupLogger;
};

const consoleLogger: CleanupLogger = {
  info: (value) => console.info(value),
  error: (value) => console.error(value),
};

const defaultDependencies: ScheduledDependencies = {
  now: () => new Date(),
  repository: (env) => new D1TicketRepository(env.DB),
  logger: consoleLogger,
};

export function createScheduledHandler(dependencies: ScheduledDependencies) {
  return async (_controller: ScheduledController, env: Env) => {
    await cleanupExpiredEdgeTickets(
      dependencies.now(),
      dependencies.repository(env),
      dependencies.logger,
    );
  };
}

export default {
  scheduled: createScheduledHandler(defaultDependencies),
} satisfies ExportedHandler<Env>;
