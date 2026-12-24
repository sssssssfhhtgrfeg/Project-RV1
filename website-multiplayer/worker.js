const SECURITY_HEADERS = {
  'Content-Security-Policy':
    "default-src 'none'; script-src 'self' https://static.cloudflareinsights.com; style-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; object-src 'none'; connect-src 'self' https://cloudflareinsights.com",
  'Strict-Transport-Security': 'max-age=31536000; includeSubDomains',
  'X-Content-Type-Options': 'nosniff',
  'X-Frame-Options': 'DENY',
  'Referrer-Policy': 'no-referrer',
  'Permissions-Policy': 'camera=(), microphone=(), geolocation=(), payment=(), usb=()',
  'Cross-Origin-Opener-Policy': 'same-origin',
  'Cross-Origin-Resource-Policy': 'same-origin',
};

function secure(response) {
  const headers = new Headers(response.headers);
  for (const [k, v] of Object.entries(SECURITY_HEADERS)) headers.set(k, v);
  return new Response(response.body, { status: response.status, statusText: response.statusText, headers });
}

export default {
  async fetch(request, env) {
    const method = request.method.toUpperCase();
    if (method !== 'GET' && method !== 'HEAD') {
      return secure(new Response('Method Not Allowed', { status: 405, headers: { Allow: 'GET, HEAD' } }));
    }
    const url = new URL(request.url);
    if (url.pathname === '/.well-known/security.txt') {
      return secure(
        new Response(
          [
            'Contact: https://github.com/sssssssfhhtgrfeg/Project-RV1/security/advisories/new',
            'Expires: 2027-12-31T00:00:00.000Z',
            'Preferred-Languages: en',
            'Canonical: https://project-r-multiplayer-42pxnu.freebuff.site/.well-known/security.txt',
            '',
          ].join('\n'),
          { status: 200, headers: { 'Content-Type': 'text/plain; charset=utf-8' } },
        ),
      );
    }
    return secure(await env.ASSETS.fetch(request));
  },
};
