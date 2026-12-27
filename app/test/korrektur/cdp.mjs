// Steuert das Einstellungsfenster der Test-Instanz ueber die Debug-Schnittstelle von WebView2.
// Aufruf: node cdp.mjs <port> eval "<JavaScript, darf await enthalten>"
//         node cdp.mjs <port> bild <datei.png>
const [port, was, arg] = process.argv.slice(2);
const liste = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
const seite = liste.find(s => s.type === 'page' && s.url.includes('einstellungen'));
if (!seite) { console.log('KEIN FENSTER', JSON.stringify(liste.map(s => s.url))); process.exit(2); }
const ws = new WebSocket(seite.webSocketDebuggerUrl);
await new Promise((ok, f) => { ws.onopen = ok; ws.onerror = f; });
let nr = 0;
const offen = new Map();
ws.onmessage = e => { const m = JSON.parse(e.data); if (m.id && offen.has(m.id)) { offen.get(m.id)(m); offen.delete(m.id); } };
const ruf = (method, params = {}) => new Promise(ok => { const id = ++nr; offen.set(id, ok); ws.send(JSON.stringify({ id, method, params })); });
if (was === 'eval') {
  const r = await ruf('Runtime.evaluate', { expression: `(async () => { ${arg} })()`, awaitPromise: true, returnByValue: true });
  if (r.result?.exceptionDetails) { console.log('FEHLER', JSON.stringify(r.result.exceptionDetails.exception?.description ?? r.result.exceptionDetails)); process.exitCode = 1; }
  else console.log(typeof r.result?.result?.value === 'string' ? r.result.result.value : JSON.stringify(r.result?.result?.value));
} else if (was === 'bild') {
  const r = await ruf('Page.captureScreenshot', { format: 'png' });
  (await import('node:fs')).writeFileSync(arg, Buffer.from(r.result.data, 'base64'));
  console.log('Bild', arg);
}
ws.close();
