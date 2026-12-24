const SECURITY_HEADERS = {
  'Content-Security-Policy':
    "default-src 'none'; script-src 'self' https://static.cloudflareinsights.com; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self' https://cloudflareinsights.com; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; object-src 'none'; upgrade-insecure-requests",
  'Strict-Transport-Security': 'max-age=31536000; includeSubDomains',
  'X-Content-Type-Options': 'nosniff',
  'X-Frame-Options': 'DENY',
  'Referrer-Policy': 'no-referrer',
  'Permissions-Policy': 'accelerometer=(), autoplay=(), camera=(), display-capture=(), geolocation=(), gyroscope=(), magnetometer=(), microphone=(), midi=(), payment=(), publickey-credentials-get=(), screen-wake-lock=(), serial=(), usb=(), xr-spatial-tracking=()',
  'Cross-Origin-Opener-Policy': 'same-origin',
  'Cross-Origin-Resource-Policy': 'same-origin',
  'X-Permitted-Cross-Domain-Policies': 'none',
};

const BLOCKED_PATH_PREFIXES = [
  '/.env',
  '/.git',
  '/wp-admin',
  '/wp-login',
  '/wp-content',
  '/wp-includes',
  '/xmlrpc.php',
  '/phpmyadmin',
  '/pma',
  '/vendor/',
  '/cgi-bin/',
  '/server-status',
];

function withSecurityHeaders(response) {
  const headers = new Headers(response.headers);
  for (const [name, value] of Object.entries(SECURITY_HEADERS)) {
    headers.set(name, value);
  }
  headers.delete('X-Powered-By');
  headers.delete('Server');
  return new Response(response.body, {
    status: response.status,
    statusText: response.statusText,
    headers,
  });
}

function plain(status, text, extraHeaders = {}) {
  return withSecurityHeaders(
    new Response(text, {
      status,
      headers: {
        'Content-Type': 'text/plain; charset=utf-8',
        'Cache-Control': 'no-store',
        ...extraHeaders,
      },
    }),
  );
}

export default {
  async fetch(request, env) {
    const method = request.method.toUpperCase();
    if (method !== 'GET' && method !== 'HEAD') {
      return plain(405, 'Method Not Allowed', { Allow: 'GET, HEAD' });
    }

    let pathname = '/';
    try {
      pathname = new URL(request.url).pathname.toLowerCase();
    } catch {
      return plain(400, 'Bad Request');
    }

    if (pathname === '/.well-known/security.txt') {
      return plain(
        200,
        [
          'Contact: https://github.com/sssssssfhhtgrfeg/Project-RV1/security/advisories/new',
          'Expires: 2027-12-31T00:00:00.000Z',
          'Preferred-Languages: en',
          'Canonical: https://project-r-b6qqdc.freebuff.site/.well-known/security.txt',
          'Policy: https://github.com/sssssssfhhtgrfeg/Project-RV1/security/policy',
          '',
        ].join('\n'),
      );
    }

    if (BLOCKED_PATH_PREFIXES.some((prefix) => pathname.startsWith(prefix))) {
      return plain(404, 'Not Found');
    }

    const upstream = await env.ASSETS.fetch(request);
    const response = withSecurityHeaders(upstream);
    if (pathname.endsWith('.html') || pathname === '/') {
      const headers = new Headers(response.headers);
      headers.set('Cache-Control', 'public, max-age=300, must-revalidate');
      return new Response(response.body, { status: response.status, statusText: response.statusText, headers });
    }
    return response;
  },
};
