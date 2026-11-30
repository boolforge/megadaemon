#!/usr/bin/env node
/*
 * online_forwarder.mjs — reenvía las peticiones del Language Server REAL al
 * endpoint real de Google con una cadencia deliberadamente humana.
 *
 * POR QUÉ EXISTE
 * --------------
 * El LS real sabe hablar solo: trae su propio User-Agent, su propio OAuth y
 * su propio TLS. Lo que NO trae es un modo de "ir despacio". Este forwarder
 * es el único punto donde se puede medir y limitar el ritmo, sin tocar ni un
 * byte del contenido de la petición.
 *
 * REGLAS (todas medibles, todas aplicadas aquí):
 *   1. **Sólo rutas `/v1internal:*`**. Cualquier otra ruta se BLOQUEA en local
 *      y no sale. Google sólo ve RPCs del propio producto.
 *   2. **Serie**: una petición cada vez, nunca dos en paralelo.
 *   3. **Intervalo mínimo** entre peticiones reales (`--min-interval`, por
 *      defecto 25 s) con jitter uniforme de ±30%: el ritmo no es un patrón
 *      repetible y exacto, que es lo que delata a un script.
 *   4. **Tope duro** de peticiones reales por ejecución (`--max-requests`).
 *      Al superarlo se responde 429 EN LOCAL: la petición no sale.
 *   5. **Parada automática** ante 401/403/429/5xx: a partir de ahí no se
 *      reenvía nada más. Ante un 429 de Google, lo que se reenvía al LS es el
 *      429 real (comportamiento honesto), no un error inventado.
 *   6. **Cabeceras literales**: se reenvía lo que el LS puso, byte a byte,
 *      cambiando sólo `Host`. No se añade, quita ni falsifica nada.
 *   7. **El secreto no se registra**: el JSONL dice si había Authorization y
 *      cuánto mide, nunca qué valor tiene.
 *
 * USO
 *   node online_forwarder.mjs --port 8090 --min-interval 25 --max-requests 10 \
 *        --out recon/testruns/online_forward.jsonl
 *   # para validarlo en local (sin tocar Google):
 *   node online_forwarder.mjs --upstream-base http://127.0.0.1:8085 ...
 */
import http from 'node:http';
import https from 'node:https';
import fs from 'node:fs';
import path from 'node:path';

const argv = process.argv.slice(2);
const arg = (n, d) => { const i = argv.indexOf('--' + n); return i >= 0 && argv[i + 1] ? argv[i + 1] : d; };
const has = (n) => argv.includes('--' + n);

const PORT = parseInt(arg('port', '8090'), 10);
const UP_HOST = arg('upstream-host', 'cloudcode-pa.googleapis.com');
const UP_BASE = arg('upstream-base', 'https://' + UP_HOST);
const OUT = arg('out', 'recon/testruns/online_forward.jsonl');
const MIN_INTERVAL = parseFloat(arg('min-interval', '25'));
const MAX_REQUESTS = parseInt(arg('max-requests', '10'), 10);
const JITTER = parseFloat(arg('jitter', '0.3'));
const UP_TIMEOUT = parseInt(arg('upstream-timeout', '30'), 10);
const ALLOW_PREFIX = arg('allow-prefix', '/v1internal:');
const QUIET = has('quiet');

fs.mkdirSync(path.dirname(OUT), { recursive: true });
const fh = fs.createWriteStream(OUT, { flags: 'a' });
const log = (o) => { fh.write(JSON.stringify(o) + '\n'); };

const upUrl = new URL(UP_BASE);
const upIsHttps = upUrl.protocol === 'https:';
const upMod = upIsHttps ? https : http;

let seq = 0;
let forwarded = 0;          // peticiones REALES que han salido
let blocked = 0;            // peticiones bloqueadas en local
let aborted = false;        // parada automática
let abortReason = null;
let lastForwardAt = 0;      // marca de tiempo del último reenvío real
let chain = Promise.resolve(); // serializa: una petición cada vez

const sleep = (ms) => new Promise(r => setTimeout(r, ms));

function nextInterval() {
  const j = MIN_INTERVAL * (1 + JITTER * (2 * Math.random() - 1));
  return Math.max(0.5, j);
}

function headersOf(req) {
  const h = { ...req.headers };
  for (const k of ['host', 'connection', 'keep-alive', 'transfer-encoding',
                   'proxy-authorization', 'proxy-connection', 'upgrade', 'te', 'trailer']) {
    delete h[k];
  }
  h.host = upUrl.host;                    // único cambio: el Host correcto
  return h;
}

function forward(req, body, res) {
  return new Promise((resolve) => {
    const started = Date.now();
    const headers = headersOf(req);
    const options = {
      host: upUrl.hostname,
      port: upUrl.port || (upIsHttps ? 443 : 80),
      path: req.url,
      method: req.method,
      headers,
      timeout: UP_TIMEOUT * 1000,
    };
    const up = upMod.request(options, (ures) => {
      const chunks = [];
      ures.on('data', c => chunks.push(c));
      ures.on('end', () => {
        const payload = Buffer.concat(chunks);
        const latency = Date.now() - started;
        forwarded += 1;
        lastForwardAt = Date.now();
        const rh = { ...ures.headers };
        for (const k of ['connection', 'keep-alive', 'transfer-encoding', 'trailer', 'upgrade']) {
          delete rh[k];
        }
        res.writeHead(ures.statusCode || 502, rh);
        res.end(payload);
        log({
          kind: 'forward', seq: ++seq, t: new Date().toISOString(),
          method: req.method, path: req.url,
          upstream: upUrl.origin + req.url,
          status: ures.statusCode,
          latency_ms: latency,
          req_bytes: body.length,
          resp_bytes: payload.length,
          user_agent: req.headers['user-agent'] || null,
          auth_present: !!req.headers['authorization'],
          auth_len: (req.headers['authorization'] || '').length,
          content_type: req.headers['content-type'] || null,
          forwarded_total: forwarded,
          // Cuerpo del error: sin esto, un 403 es un callejón sin salida
          // (no se sabe si es PERMISSION_DENIED, cuota o un token de otra
          // app).  Google NO devuelve el token en el cuerpo, asi que se
          // puede registrar.  Se corta a 600 B.
          body_preview: (ures.statusCode && ures.statusCode >= 300)
            ? payload.toString('utf8').slice(0, 600)
            : null,
        });
        if (!QUIET) {
          process.stdout.write(
            `[fwd ${forwarded}/${MAX_REQUESTS}] ${req.method} ${req.url} -> ${ures.statusCode} ` +
            `(${latency} ms, ${payload.length} B)\n`);
        }
        // Parada automática ante señales de que algo va mal.
        const st = ures.statusCode || 0;
        if (st === 401 || st === 403 || st === 429 || st >= 500) {
          aborted = true;
          abortReason = 'upstream_' + st;
          log({ kind: 'abort_trigger', t: new Date().toISOString(), status: st,
                note: 'ya no se reenvia nada mas' });
        }
        resolve();
      });
    });
    up.on('timeout', () => { up.destroy(new Error('timeout upstream')); });
    up.on('error', (e) => {
      const latency = Date.now() - started;
      log({ kind: 'error', seq: ++seq, t: new Date().toISOString(),
            method: req.method, path: req.url, error: e.message, latency_ms: latency });
      res.writeHead(502, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ error: { code: 502, message: 'forwarder: ' + e.message } }));
      resolve();
    });
    if (body.length) up.write(body);
    up.end();
  });
}

function blockedResponse(res, status, why) {
  res.writeHead(status, { 'content-type': 'application/json' });
  res.end(JSON.stringify({ error: { code: status, message: 'online_forwarder: ' + why } }));
}

async function handle(req, res) {
  const chunks = [];
  req.on('data', c => chunks.push(c));
  req.on('end', () => {
    chain = chain.then(() => atender(req, res, Buffer.concat(chunks))).catch(() => {});
  });
}

async function atender(req, res, body) {
  const path = req.url || '';
  const rp = path.split('?')[0];

  if (!rp.startsWith(ALLOW_PREFIX)) {
    blocked += 1;
    log({ kind: 'blocked', seq: ++seq, t: new Date().toISOString(),
          method: req.method, path, reason: 'ruta fuera de la allowlist' });
    blockedResponse(res, 404, 'ruta fuera de la allowlist');
    return;
  }
  if (aborted) {
    blocked += 1;
    log({ kind: 'blocked', seq: ++seq, t: new Date().toISOString(),
          method: req.method, path, reason: 'parada automatica: ' + abortReason });
    blockedResponse(res, 503, 'parada automatica (' + abortReason + ')');
    return;
  }
  if (forwarded >= MAX_REQUESTS) {
    blocked += 1;
    log({ kind: 'blocked', seq: ++seq, t: new Date().toISOString(),
          method: req.method, path, reason: 'tope de peticiones alcanzado' });
    blockedResponse(res, 429, 'tope de peticiones alcanzado');
    return;
  }

  // Cadencia: nunca antes del intervalo mínimo (con jitter) desde el último reenvío.
  const target = MIN_INTERVAL;
  const since = (Date.now() - lastForwardAt) / 1000;
  let wait = 0;
  if (forwarded > 0) {
    wait = Math.max(0, nextInterval() - since);
    if (wait > 0) {
      log({ kind: 'pace', t: new Date().toISOString(), wait_s: Math.round(wait),
            next_request_in: '~' + Math.round(target) + 's' });
      await sleep(wait * 1000);
    }
  }
  await forward(req, body, res);
}

const server = http.createServer((req, res) => handle(req, res));
server.on('clientError', (e, socket) => {
  try { socket.destroy(); } catch { /* noop */ }
});
server.listen(PORT, '127.0.0.1', () => {
  const s = {
    puerto: PORT,
    upstream: upUrl.origin,
    allow_prefix: ALLOW_PREFIX,
    min_interval_s: MIN_INTERVAL,
    jitter: JITTER,
    max_requests: MAX_REQUESTS,
    log: OUT,
  };
  fs.writeFileSync(path.join(path.dirname(OUT), 'online_forwarder.json'),
                   JSON.stringify(s, null, 1));
  process.stdout.write('online_forwarder: ' + JSON.stringify(s) + '\n');
});

for (const sig of ['SIGTERM', 'SIGINT']) {
  process.on(sig, () => {
    log({ kind: 'shutdown', t: new Date().toISOString(), forwarded, blocked,
          aborted, abort_reason: abortReason });
    fh.end(() => process.exit(0));
    setTimeout(() => process.exit(0), 1500);
  });
}
