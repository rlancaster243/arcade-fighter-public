const ALLOWED_WASM_FILE_RE = /^game-app_bg\.[a-f0-9]{8,64}\.wasm$/;

function matchesIfNoneMatch(headerValue, etag) {
  if (!headerValue) {
    return false;
  }
  return headerValue
    .split(',')
    .map((part) => part.trim().replace(/^W\//i, ''))
    .some((tag) => tag === etag);
}

export async function onRequest(context) {
  const method = context.request.method;
  if (method !== 'GET' && method !== 'HEAD') {
    return new Response('Method Not Allowed', {
      status: 405,
      headers: { Allow: 'GET, HEAD' },
    });
  }

  const file = context.params && context.params.file;
  if (typeof file !== 'string' || !ALLOWED_WASM_FILE_RE.test(file)) {
    return new Response('Not Found', { status: 404 });
  }

  const acceptEncoding =
    context.request.cf && typeof context.request.cf.clientAcceptEncoding === 'string'
      ? context.request.cf.clientAcceptEncoding
      : context.request.headers.get('accept-encoding') || '';
  const useBrotli = acceptEncoding.split(',').some((part) => {
    const bits = part.trim().split(';').map((bit) => bit.trim().toLowerCase());
    if (bits[0] !== 'br') {
      return false;
    }
    const q = bits.find((bit) => bit.startsWith('q='));
    return !q || Number(q.slice(2)) > 0;
  });
  const encoding = useBrotli ? 'br' : 'gzip';
  const ext = useBrotli ? 'br' : 'gz';

  const etag = `"wasm-${file}-${encoding}"`;
  const headers = new Headers({
    'Content-Type': 'application/wasm',
    'Content-Encoding': encoding,
    'X-Wasm-Function': '1',
    Vary: 'Accept-Encoding',
    ETag: etag,
    'Cache-Control': 'public, max-age=31536000, immutable',
  });

  const ifNoneMatch = context.request.headers.get('if-none-match');
  if (matchesIfNoneMatch(ifNoneMatch, etag)) {
    return new Response(null, { status: 304, headers });
  }

  const assetUrl = new URL(`/${file}.${ext}`, context.request.url);
  const asset = await context.env.ASSETS.fetch(
    new Request(assetUrl, { method: 'GET' })
  );
  const assetType = (asset.headers.get('content-type') || '').toLowerCase();
  if (!asset.ok || assetType.includes('text/html')) {
    return new Response('Not Found', { status: 404 });
  }

  let body = asset.body;
  if (body) {
    const [probe, out] = body.tee();
    const reader = probe.getReader();
    const { value } = await reader.read();
    reader.cancel().catch(() => {});

    const bytes = value instanceof Uint8Array ? value : new Uint8Array(0);
    const prefix = new TextDecoder()
      .decode(bytes.subarray(0, 32))
      .trimStart()
      .toLowerCase();
    const looksLikeHtml =
      prefix.startsWith('<!doctype') || prefix.startsWith('<html');
    const invalidGzip =
      ext === 'gz' &&
      (bytes.length < 2 || bytes[0] !== 0x1f || bytes[1] !== 0x8b);

    if (looksLikeHtml || invalidGzip) {
      out.cancel().catch(() => {});
      return new Response('Not Found', { status: 404 });
    }
    body = out;
  }

  const contentLength = asset.headers.get('content-length');
  if (contentLength) {
    headers.set('Content-Length', contentLength);
  }

  if (method === 'HEAD' && body) {
    body.cancel().catch(() => {});
  }

  return new Response(method === 'HEAD' ? null : body, {
    status: 200,
    headers,
    encodeBody: 'manual',
  });
}
