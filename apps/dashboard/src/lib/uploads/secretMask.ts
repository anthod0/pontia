export function hasControl(value: string): boolean {
  return Array.from(value).some((c) => c.charCodeAt(0) < 32 || c.charCodeAt(0) === 127);
}

export function secretSizeValid(value: string): boolean {
  return value.length > 0 && new TextEncoder().encode(value).length <= 65536;
}
