import { expect, test } from "bun:test";
import { cookieName, strip, cleanCookie, validRedirect } from "../src/auth/cookies";

test("reserved cookies stay isolated", () => {
  const h = new Headers({ cookie: cookieName + "=jwt; a=1; " + cookieName + "_99=internal" });
  expect(strip(h)).toBe("jwt");
  expect(h.get("cookie")).toBe("a=1");
  expect(strip(new Headers({ cookie: cookieName + "=a; " + cookieName + "=b" }))).toBeUndefined();
  expect(cleanCookie(cookieName.toUpperCase() + "=bad")).toBeUndefined();
  expect(cleanCookie("a=1; DOMAIN =example.org; Secure")).toBe("a=1; Secure");
});

test("relative redirects only", () => {
  for (const bad of [
    "",
    "//evil",
    "/\\evil",
    "/\n",
    "/__pontia_auth?q",
    "/__pontia_auth/x",
    "/" + "a".repeat(4096),
  ])
    expect(validRedirect(bad)).toBeFalse();
  expect(validRedirect("/?next=//example.com")).toBeTrue();
});
