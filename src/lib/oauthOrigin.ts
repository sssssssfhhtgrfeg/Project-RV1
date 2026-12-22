export function isTrustedOAuthOrigin(origin: string): boolean {
  return origin === window.location.origin;
}
