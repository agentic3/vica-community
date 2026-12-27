// Attrappe fuer den Selbsttest der Korrektur. Laeuft nur auf 127.0.0.1, kostet nichts.
// Sie spricht beide Formen: die Messages API von Anthropic (/v1/messages) und Chat Completions, wie OpenAI,
// OpenRouter, Ollama und eigene Dienste sie haben (/v1/chat/completions). Dazu die Modell-Liste (/v1/models).
// Aufruf: node attrappe.mjs <port> <protokoll.jsonl>
import { createServer } from 'node:http';
import { appendFileSync } from 'node:fs';

const [port, protokoll] = [Number(process.argv[2]), process.argv[3]];

function korrigiert(t) {
  let s = t.replace(/tesst/g, 'Test').replace(/wier/g, 'wir').replace(/morgn/g, 'morgen').replace(/Test ob/g, 'Test, ob');
  s = s.charAt(0).toUpperCase() + s.slice(1);
  if (!/[.!?]$/.test(s)) s += '.';
  return s;
}

createServer((req, res) => {
  let roh = '';
  req.setEncoding('utf8');
  req.on('data', d => (roh += d));
  req.on('end', async () => {
    let b = {};
    try { b = JSON.parse(roh); } catch {}
    const pfad = req.url.split('?')[0];
    const chat = pfad === '/v1/chat/completions';
    // Anthropic: system als eigenes Feld, eine Nachricht. Chat: erst system, dann user.
    const system = chat ? (b.messages?.[0]?.role === 'system' ? b.messages[0].content : '') : (b.system ?? '');
    const frage = chat ? b.messages?.[1] : b.messages?.[0];
    const inhalt = frage?.content ?? '';
    const text = (inhalt.match(/^<text>\n([\s\S]*)\n<\/text>$/) || [])[1];
    const art = system.includes('<sprachprofil>\n') ? 'profil' : system.includes('<vorgabe>\n') ? 'befehl' : system.includes('und Grammatik') ? 'grammatik' : system.includes('Korrigiere nur Rechtschreibung') ? 'rechtschreibung' : '?';
    const auth = req.headers['authorization'] || '';
    appendFileSync(protokoll, JSON.stringify({
      zeit: new Date().toISOString(), methode: req.method, pfad: req.url,
      version: req.headers['anthropic-version'], inhaltstyp: req.headers['content-type'],
      bearer: auth.startsWith('Bearer '), schluessel_laenge: auth.replace(/^Bearer /, '').length, x_api_key: 'x-api-key' in req.headers,
      modell: b.model, max_tokens: b.max_tokens, thinking: b.thinking, output_config: b.output_config,
      reasoning_effort: b.reasoning_effort, reasoning: b.reasoning, stream: b.stream,
      felder: Object.keys(b).sort(), nachrichten: b.messages?.length, rolle: frage?.role, marken: text !== undefined,
      art, vorgabe: (system.match(/<(?:vorgabe|sprachprofil)>\n([\s\S]*?)\n<\/(?:vorgabe|sprachprofil)>/) || [])[1] ?? null, text,
    }) + '\n');
    const json = (status, o) => { res.writeHead(status, { 'content-type': 'application/json' }); res.end(JSON.stringify(o)); };

    // Modell-Liste: mit der Kopfzeile von Anthropic dessen Form, sonst die von OpenAI
    if (req.method === 'GET' && pfad === '/v1/models') {
      await new Promise(r => setTimeout(r, 250));
      if (req.headers['anthropic-version']) {
        return json(200, { data: [
          { type: 'model', id: 'claude-sonnet-5-6', display_name: 'Claude Sonnet 5.6' },
          { type: 'model', id: 'claude-haiku-5-5', display_name: 'Claude Haiku 5.5' },
        ], has_more: false });
      }
      return json(200, { object: 'list', data: [
        { id: 'probe-klein:4b', object: 'model' }, { id: 'probe-gross:26b', object: 'model' },
        { id: 'ohne-denken', object: 'model' }, { id: 'denker', object: 'model' }, { id: 'text-embedding-probe', object: 'model' },
      ] });
    }

    await new Promise(r => setTimeout(r, 700));
    if (req.method !== 'POST' || (pfad !== '/v1/messages' && !chat)) return json(404, { type: 'error', error: { type: 'not_found_error', message: 'nicht hier' } });
    if (text === undefined) return json(400, { type: 'error', error: { type: 'invalid_request_error', message: 'Text ohne Marken' } });
    if (text.includes('FEHLER401')) return json(401, chat ? { error: { message: 'Incorrect API key provided', type: 'invalid_request_error', code: 'invalid_api_key' } } : { type: 'error', error: { type: 'authentication_error', message: 'invalid bearer token' } });
    if (text.includes('UEBERLASTET')) return json(529, { type: 'error', error: { type: 'overloaded_error', message: 'Overloaded' } });

    let antwort;
    if (chat) {
      const bekannt = ['probe-klein:4b', 'probe-gross:26b', 'ohne-denken', 'denker'];
      if (!bekannt.includes(b.model)) return json(404, { error: { message: `model "${b.model}" not found, try pulling it first`, type: 'api_error' } });
      // Wie manche lokale Modelle: Das Feld zum Abschalten des Denkens wird abgelehnt
      if (b.model === 'ohne-denken' && (b.reasoning_effort !== undefined || b.reasoning !== undefined)) return json(400, { error: { message: `${b.model} does not support thinking`, type: 'invalid_request_error' } });
      antwort = (t, grund = 'stop') => json(200, { id: 'chatcmpl-test', object: 'chat.completion', model: b.model,
        choices: [{ index: 0, message: { role: 'assistant', content: t === null ? null : (b.model === 'denker' ? '<think>\nMal sehen, was hier falsch ist.\n</think>\n\n' : '') + t, ...(t === null ? { refusal: 'Das mache ich nicht.' } : {}) }, finish_reason: grund }],
        usage: { prompt_tokens: 1, completion_tokens: 1, total_tokens: 2 } });
    } else {
      antwort = (t, stop = 'end_turn') => json(200, { id: 'msg_test', type: 'message', role: 'assistant', model: b.model, content: t === null ? [] : [{ type: 'text', text: t }], stop_reason: stop, usage: { input_tokens: 1, output_tokens: 1 } });
    }
    if (text.includes('ABLEHNEN')) return antwort(null, chat ? 'stop' : 'refusal');
    if (text.includes('RICHTIG')) return antwort(text);
    if (text.includes('AUSUFERN')) return antwort(text + ' Und hier kommt noch sehr viel mehr Text, den niemand bestellt hat, damit der Schutz vor dem Umschreiben greift. '.repeat(3));
    if (art === 'befehl') return antwort('Guten Tag, ' + korrigiert(text) + ' Vielen Dank für Ihre Mühe.');
    if (art === 'profil') return antwort('Kurz gesagt: ' + korrigiert(text));
    if (art === 'grammatik') return antwort(korrigiert(text).replace(/wegen dem/g, 'wegen des'));
    return antwort(korrigiert(text));
  });
}).listen(port, '127.0.0.1', () => console.log('Attrappe bereit auf 127.0.0.1:' + port));
