/** The local lab: serves the built site and keeps experiments on disk. Loopback only. */
import { existsSync, readFileSync, statSync } from 'node:fs';
import { createServer, type IncomingMessage, type Server, type ServerResponse } from 'node:http';
import { extname, join, normalize, sep } from 'node:path';
import { readExperiment } from '@edge/engine';
import type { RunStore } from './store.ts';

const TYPES: Record<string, string> = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json',
  '.csv': 'text/csv; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.woff2': 'font/woff2',
  '.txt': 'text/plain; charset=utf-8',
};
const LIMIT = 32 * 1024 * 1024;

export function createLab(site: string, store: RunStore): Server {
  return createServer((request, response) => {
    handle(request, response, site, store).catch((error: Error) => {
      if (!response.headersSent) send(response, 400, { error: error.message });
      else response.end();
    });
  });
}

function send(response: ServerResponse, status: number, body: unknown) {
  response.writeHead(status, { 'content-type': 'application/json', 'cache-control': 'no-store' });
  response.end(JSON.stringify(body));
}

async function handle(
  request: IncomingMessage,
  response: ServerResponse,
  site: string,
  store: RunStore,
) {
  // A page on another site can reach localhost through a rebound domain name. Check the host.
  const host = (request.headers.host ?? '').replace(/:\d+$/, '');
  if (!['localhost', '127.0.0.1'].includes(host))
    return send(response, 403, { error: 'Unknown host.' });
  const path = decodeURIComponent(new URL(request.url ?? '/', 'http://localhost').pathname);
  if (path.startsWith('/api/')) return api(request, response, path, store);
  if (request.method !== 'GET' && request.method !== 'HEAD')
    return send(response, 405, { error: 'Read only.' });

  const relative = normalize(path).replace(/^[/\\]+/, '');
  if (relative.split(sep).includes('..')) return send(response, 403, { error: 'Not allowed.' });
  let file = join(site, relative);
  if (existsSync(file) && statSync(file).isDirectory()) {
    if (!path.endsWith('/')) {
      response.writeHead(302, { location: `${path}/` });
      return response.end();
    }
    file = join(file, 'index.html');
  }
  if (!existsSync(file)) return send(response, 404, { error: 'Not found.' });
  response.writeHead(200, {
    'content-type': TYPES[extname(file)] ?? 'application/octet-stream',
    'x-content-type-options': 'nosniff',
  });
  response.end(readFileSync(file));
}

async function api(
  request: IncomingMessage,
  response: ServerResponse,
  path: string,
  store: RunStore,
) {
  if (path === '/api/health') return send(response, 200, { edge: true, folder: store.folder });
  // Browsers do not let other sites send this header without permission, which is never given.
  if (request.method !== 'GET' && request.headers['x-edge'] !== '1') {
    return send(response, 403, { error: 'Missing header.' });
  }
  if (path === '/api/experiments' && request.method === 'GET')
    return send(response, 200, store.list());
  const id = /^\/api\/experiments\/([0-9a-f]{12})$/.exec(path)?.[1];
  if (!id) return send(response, 404, { error: 'Not found.' });
  if (request.method === 'PUT') {
    const experiment = readExperiment(await body(request));
    if (experiment.id !== id) return send(response, 400, { error: 'The id does not match.' });
    store.save(experiment);
    return send(response, 200, { saved: id });
  }
  if (request.method === 'DELETE') {
    store.remove(id);
    return send(response, 200, { removed: id });
  }
  return send(response, 405, { error: 'Method not allowed.' });
}

async function body(request: IncomingMessage): Promise<string> {
  const parts: Buffer[] = [];
  let size = 0;
  for await (const part of request) {
    size += (part as Buffer).length;
    if (size > LIMIT) throw new Error('The experiment is too large.');
    parts.push(part as Buffer);
  }
  return Buffer.concat(parts).toString('utf8');
}
