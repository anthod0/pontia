export const day = 86_400_000;
export const ranges = ["24h", "3d", "7d", "30d", "all"] as const;
export type GraphRange = (typeof ranges)[number];

export function timeWindow(range: GraphRange, earliest: number, end: number) {
  const days = { "24h": 1, "3d": 3, "7d": 7, "30d": 30 };
  const span = range === "all" ? Math.max(day, end - earliest) : days[range] * day;
  return { start: end - span, span };
}

export const farDepth = 1900;
export function graphDepth(age: number, span: number) {
  return (age / span) * farDepth;
}

export function histogram(times: number[], start: number, end: number) {
  const bins = Array<number>(48).fill(0);
  for (const time of times) {
    if (time < start || time > end) continue;
    const i = Math.floor(((time - start) / (end - start)) * bins.length);
    bins[Math.min(bins.length - 1, i)]++;
  }
  return bins;
}

export function timeTicks(start: number, end: number, locale: string) {
  const span = end - start;
  const date = new Date(start);
  date.setHours(0, 0, 0, 0);
  let advance: () => void;
  let format: Intl.DateTimeFormatOptions;
  if (span <= day) {
    format = { hour: "2-digit", minute: "2-digit" };
    advance = () => date.setHours(date.getHours() + 6);
  } else if (span <= 30 * day) {
    format = { month: "short", day: "numeric" };
    const stride = span <= 3 * day ? 1 : span <= 7 * day ? 2 : 7;
    advance = () => date.setDate(date.getDate() + stride);
  } else {
    format = { month: "short" };
    date.setDate(1);
    const stride = Math.max(1, Math.ceil(span / (day * 31 * 5)));
    advance = () => date.setMonth(date.getMonth() + stride);
  }
  const formatter = new Intl.DateTimeFormat(locale, format);
  const ticks = [];
  for (; date.getTime() <= end; advance()) {
    if (date.getTime() >= start)
      ticks.push({ time: date.getTime(), label: formatter.format(date) });
  }
  return ticks;
}
