import { sql } from "drizzle-orm";

export const timestamp = sql`(strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))`;
