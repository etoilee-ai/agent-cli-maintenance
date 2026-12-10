import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export class HttpError extends Error {
  constructor(status, url) { super(`HTTP ${status}: ${url}`); this.status = status; }
}
export class NotPublished extends Error {}

export async function bytes(url, { fetcher = fetch, limit = 100 * 1024 * 1024 } = {}) {
  const target = new URL(url);
  assert.equal(target.protocol, 'https:');
  assert.ok(!target.username && !target.password, 'Credentials in download URLs are forbidden');
  const response = await fetcher(url, { redirect: 'error', signal: AbortSignal.timeout(30_000) });
  if (!response.ok) throw new HttpError(response.status, url);
  const chunks = [];
  let size = 0;
  for await (const chunk of response.body) {
    size += chunk.length;
    assert.ok(size <= limit, `Download exceeds ${limit} bytes: ${url}`);
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
}

export async function waitForPublication(work, { timeout = 180_000, interval = 5000, sleep = delay, now = Date.now } = {}) {
  const deadline = now() + timeout;
  let lastError;
  for (;;) {
    if (lastError && now() >= deadline) throw lastError;
    try { return await work(); }
    catch (error) {
      const retry = error instanceof NotPublished || error instanceof TypeError || error.name === 'TimeoutError' ||
        (error instanceof HttpError && (error.status === 404 || error.status === 429 || error.status >= 500));
      if (!retry || now() >= deadline) throw error;
      lastError = error;
      await sleep(Math.min(interval, Math.max(0, deadline - now())));
    }
  }
}
