// Движок живёт в отдельном потоке: страница не замирает, пока он читает.
let w, ready;
const enc = new TextEncoder(), dec = new TextDecoder();
ready = fetch('axiom.wasm').then(r => { if (!r.ok) throw Error('движок не загрузился'); return r.arrayBuffer() })
  .then(b => WebAssembly.instantiate(b, {})).then(r => { w = r.instance.exports });
function call(cmd, arg) {
  const c = enc.encode(cmd + '\0'), a = typeof arg === 'string' ? enc.encode(arg) : new Uint8Array(arg || 0);
  const n = c.length + a.length, p = w.room(n);
  const m = new Uint8Array(w.memory.buffer);
  m.set(c, p); m.set(a, p + c.length);
  const q = w.run(p, n);
  return new Uint8Array(w.memory.buffer, q, w.size()).slice();
}
onmessage = async e => {
  const { id, cmd, arg } = e.data;
  try {
    await ready;
    const t = performance.now(), o = call(cmd, arg), ms = performance.now() - t;
    if (cmd === 'save') postMessage({ id, ms, out: o }, [o.buffer]);
    else postMessage({ id, ms, out: JSON.parse(dec.decode(o)) });
  } catch (x) { postMessage({ id, error: String(x.message || x) }) }
};
