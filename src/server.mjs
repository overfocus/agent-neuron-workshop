// The workshop's page, on this computer only. It can press your buttons, so every request needs the token in the page's
// address, and one that names another host is refused: another site open in the same browser can do neither.
import { randomBytes } from 'node:crypto';
import { readFileSync } from 'node:fs';
import http from 'node:http';

const PAGE = new URL('page.html', import.meta.url);

/** @param {Awaited<ReturnType<import('./workshop.mjs').openWorkshop>>} w */
export async function servePage(w, { port = 0, note = '' } = {}) {
  const token = randomBytes(16).toString('hex');
  const watchers = new Set();
  let last = '';
  let offers = [];
  // Looked at again now and then, so a model that is pulled meanwhile turns up.
  const look = async () => { offers = await w.offers(); };
  await look();
  const looking = setInterval(look, 10_000);
  const view = () => {
    const { cards, ideas } = w.state();
    return JSON.stringify({
      project: w.repo.split('/').at(-1), branch: w.branch, note, over: w.over, usd: w.spent(), total: w.total, models: w.models(), offers, github: w.github?.state,
      ideas: Object.values(ideas).map(({ id, title, column, why, asking }) => ({ id, title, column, why, ask: column === 'Asking' ? asking : undefined })),
      cards: Object.values(cards).map((c) => ({
        id: c.id, title: c.title, text: c.text, checks: c.checks, priority: c.priority, column: c.column, why: c.why, tries: c.tries, since: c.since,
        usd: w.spent(c.id), limit: c.limit, from: c.from, issue: c.issue, wish: c.wish, branch: c.column === 'Done' ? w.branch : c.task?.branch, changed: Boolean(c.commit ?? c.task?.commit),
        redo: ['Approve', 'Stuck'].includes(c.column) && Boolean(c.task && !c.task.stopped), ask: ['Approve', 'Stuck'].includes(c.column) ? c.asking : undefined,
      })),
    });
  };
  const body = (req) => new Promise((done, fail) => {
    let s = '';
    req.on('data', (d) => { s += d; if (s.length > 100_000) { fail(new Error('too long')); req.destroy(); } });
    req.on('end', () => { try { done(JSON.parse(s || '{}')); } catch (e) { fail(e); } });
    req.on('error', fail);
  });
  const json = (res, code, value) => { res.writeHead(code, { 'content-type': 'application/json' }); res.end(JSON.stringify(value)); };
  const lines = (s) => String(s ?? '').split('\n').map((x) => x.trim()).filter(Boolean);

  async function act(p) {
    if (p.do === 'idea') { if (!String(p.text ?? '').trim()) return { ok: false, why: 'Say what you want first.' }; w.idea(p.text); } else if (p.do === 'add') w.add({ title: p.title, text: p.text, checks: lines(p.checks) });
    else if (p.do === 'edit') w.edit({ id: p.id, title: p.title, text: p.text, checks: lines(p.checks) });
    else if (p.do === 'choose') return w.choose(p.id, p.option);
    else if (['ready', 'back', 'drop', 'redo', 'priority'].includes(p.do)) w.move(p.id, p.do, { note: p.note, priority: p.priority });
    else if (p.do === 'model') {
      try { w.give(p.job, String(p.who ?? '').trim()); } catch (e) { return { ok: false, why: e.message }; }
    }
    else if (p.do === 'publish') {
      if (!w.github) return { ok: false, why: 'open the workshop with --github first' };
      try { return { ok: true, url: await w.github.publish(p.commit) }; } catch (e) { return { ok: false, why: e.message }; }
    }
    else if (p.do === 'latest') {
      if (!w.github) return { ok: false, why: 'open the workshop with --github first' };
      try { return { ok: true, commit: await w.github.latest(p.commit) }; } catch (e) { return { ok: false, why: e.message }; }
    }
    else if (p.do === 'close') {
      const busy = Object.values(w.state().cards).find((c) => ['Building', 'Review', 'Landing'].includes(c.column));
      if (busy && !p.now) return { ok: false, why: `${busy.id} is being worked on, and what it did so far would be lost` };
      if (w.github?.state.busy && !p.now) return { ok: false, why: 'the latest from GitHub is being tested' };
      setTimeout(() => w.close(), 100); // after the answer is out
    } else return { ok: false, why: 'no such move' };
    return { ok: true };
  }

  const server = http.createServer(async (req, res) => {
    const url = new URL(req.url, 'http://x');
    if (req.headers.host !== `127.0.0.1:${server.address().port}` || url.searchParams.get('t') !== token) return json(res, 403, { ok: false, why: 'open the address the terminal printed' });
    try {
      if (req.method === 'POST' && url.pathname === '/do') {
        const p = await body(req);
        if (p.do !== 'latest') return json(res, 200, await act(p));
        // The tests may take longer than a caller waits in silence. Spaces before JSON mean nothing.
        res.writeHead(200, { 'content-type': 'application/json' });
        const alive = setInterval(() => res.write(' '), 20_000);
        res.write(' ');
        try { return res.end(JSON.stringify(await act(p))); } finally { clearInterval(alive); }
      }
      if (req.method === 'GET' && ['/publish', '/latest'].includes(url.pathname)) {
        if (!w.github) return json(res, 200, { ok: false, why: 'open the workshop with --github first' });
        return json(res, 200, { ok: true, ...await (url.pathname === '/latest' ? w.github.news() : w.github.preview()) });
      }
      if (req.method === 'GET' && url.pathname === '/diff') {
        res.writeHead(200, { 'content-type': 'text/plain; charset=utf-8', 'x-content-type-options': 'nosniff' });
        return res.end(w.diff(url.searchParams.get('id')));
      }
      if (req.method === 'GET' && url.pathname === '/') {
        res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store', 'referrer-policy': 'no-referrer', 'content-security-policy': "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'" });
        return res.end(readFileSync(PAGE));
      }
      if (req.method === 'GET' && url.pathname === '/events') {
        res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-store' });
        watchers.add(res);
        req.on('close', () => watchers.delete(res));
        return res.write(`data: ${view()}\n\n`);
      }
      return json(res, 404, { ok: false, why: 'no such page' });
    } catch (e) {
      return res.headersSent ? res.end() : json(res, 400, { ok: false, why: e.message });
    }
  });
  await new Promise((done, fail) => { server.on('error', fail); server.listen(port, '127.0.0.1', done); });
  const timer = setInterval(() => {
    const now = view();
    if (now === last) return;
    last = now;
    for (const r of watchers) r.write(`data: ${now}\n\n`);
  }, 150);
  return {
    url: `http://127.0.0.1:${server.address().port}/?t=${token}`,
    close() { clearInterval(timer); clearInterval(looking); server.closeAllConnections(); server.close(); },
  };
}
