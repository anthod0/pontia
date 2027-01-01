export const cookieName = "__Host-pontia_preview";

export function strip(headers: Headers) {
  let token: string | undefined;
  const keep = [];
  for (const pair of (headers.get("cookie") ?? "")
    .split(";")
    .map((p) => p.trim())
    .filter(Boolean)) {
    const name = pair.split("=", 1)[0].trim();
    if (name === cookieName) {
      if (token !== undefined || !pair.includes("=")) return;
      token = pair.slice(pair.indexOf("=") + 1);
    } else if (!name.startsWith(cookieName + "_")) keep.push(pair);
  }
  if (keep.length) headers.set("cookie", keep.join("; "));
  else headers.delete("cookie");
  return token;
}

export function cleanCookie(value: string) {
  const [pair, ...attrs] = value.split(";").map((p) => p.trim());
  if (
    !pair.includes("=") ||
    !pair.split("=")[0].trim() ||
    pair.toLowerCase().startsWith(cookieName.toLowerCase())
  )
    return;
  return [pair, ...attrs.filter((a) => !/^domain\s*(=|$)/i.test(a))].join("; ");
}

export function validRedirect(value: string) {
  return (
    /^\/(?![/\\])/.test(value) &&
    new TextEncoder().encode(value).length <= 4096 &&
    !Array.from(value).some((c) => c.charCodeAt(0) < 32 || c.charCodeAt(0) === 127) &&
    !/^\/__pontia_auth([/?#]|$)/.test(value)
  );
}
