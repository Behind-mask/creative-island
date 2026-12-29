// The phone's half of a transfer. Browsers keep their own encryption (crypto.subtle) from pages
// that did not come over HTTPS, so ChaCha20-Poly1305 (RFC 8439) is written out here. The key is the
// part of the address after the "#", which a browser never sends.
"use strict";

/** XOR `data` with the key stream, from block `counter` on. All of it must begin at a multiple of 4. */
function chacha(key, nonce, counter, data) {
  const k = new Uint32Array(key.slice().buffer), n = new Uint32Array(nonce.slice().buffer);
  const whole = data.length >>> 6, out = new Uint32Array(data.buffer, data.byteOffset, whole * 16);
  const last = new Uint32Array(16);
  for (let b = 0; b < Math.ceil(data.length / 64); b++) {
    let a0 = 0x61707865, a1 = 0x3320646e, a2 = 0x79622d32, a3 = 0x6b206574;
    let b0 = k[0], b1 = k[1], b2 = k[2], b3 = k[3], c0 = k[4], c1 = k[5], c2 = k[6], c3 = k[7];
    let d0 = counter + b, d1 = n[0], d2 = n[1], d3 = n[2];
    for (let i = 0; i < 10; i++) {
      a0 = a0 + b0 | 0; d0 ^= a0; d0 = d0 << 16 | d0 >>> 16; c0 = c0 + d0 | 0; b0 ^= c0; b0 = b0 << 12 | b0 >>> 20;
      a0 = a0 + b0 | 0; d0 ^= a0; d0 = d0 << 8 | d0 >>> 24; c0 = c0 + d0 | 0; b0 ^= c0; b0 = b0 << 7 | b0 >>> 25;
      a1 = a1 + b1 | 0; d1 ^= a1; d1 = d1 << 16 | d1 >>> 16; c1 = c1 + d1 | 0; b1 ^= c1; b1 = b1 << 12 | b1 >>> 20;
      a1 = a1 + b1 | 0; d1 ^= a1; d1 = d1 << 8 | d1 >>> 24; c1 = c1 + d1 | 0; b1 ^= c1; b1 = b1 << 7 | b1 >>> 25;
      a2 = a2 + b2 | 0; d2 ^= a2; d2 = d2 << 16 | d2 >>> 16; c2 = c2 + d2 | 0; b2 ^= c2; b2 = b2 << 12 | b2 >>> 20;
      a2 = a2 + b2 | 0; d2 ^= a2; d2 = d2 << 8 | d2 >>> 24; c2 = c2 + d2 | 0; b2 ^= c2; b2 = b2 << 7 | b2 >>> 25;
      a3 = a3 + b3 | 0; d3 ^= a3; d3 = d3 << 16 | d3 >>> 16; c3 = c3 + d3 | 0; b3 ^= c3; b3 = b3 << 12 | b3 >>> 20;
      a3 = a3 + b3 | 0; d3 ^= a3; d3 = d3 << 8 | d3 >>> 24; c3 = c3 + d3 | 0; b3 ^= c3; b3 = b3 << 7 | b3 >>> 25;
      a0 = a0 + b1 | 0; d3 ^= a0; d3 = d3 << 16 | d3 >>> 16; c2 = c2 + d3 | 0; b1 ^= c2; b1 = b1 << 12 | b1 >>> 20;
      a0 = a0 + b1 | 0; d3 ^= a0; d3 = d3 << 8 | d3 >>> 24; c2 = c2 + d3 | 0; b1 ^= c2; b1 = b1 << 7 | b1 >>> 25;
      a1 = a1 + b2 | 0; d0 ^= a1; d0 = d0 << 16 | d0 >>> 16; c3 = c3 + d0 | 0; b2 ^= c3; b2 = b2 << 12 | b2 >>> 20;
      a1 = a1 + b2 | 0; d0 ^= a1; d0 = d0 << 8 | d0 >>> 24; c3 = c3 + d0 | 0; b2 ^= c3; b2 = b2 << 7 | b2 >>> 25;
      a2 = a2 + b3 | 0; d1 ^= a2; d1 = d1 << 16 | d1 >>> 16; c0 = c0 + d1 | 0; b3 ^= c0; b3 = b3 << 12 | b3 >>> 20;
      a2 = a2 + b3 | 0; d1 ^= a2; d1 = d1 << 8 | d1 >>> 24; c0 = c0 + d1 | 0; b3 ^= c0; b3 = b3 << 7 | b3 >>> 25;
      a3 = a3 + b0 | 0; d2 ^= a3; d2 = d2 << 16 | d2 >>> 16; c1 = c1 + d2 | 0; b0 ^= c1; b0 = b0 << 12 | b0 >>> 20;
      a3 = a3 + b0 | 0; d2 ^= a3; d2 = d2 << 8 | d2 >>> 24; c1 = c1 + d2 | 0; b0 ^= c1; b0 = b0 << 7 | b0 >>> 25;
    }
    const to = b < whole ? out : last, i = b < whole ? b * 16 : 0;
    to[i] ^= a0 + 0x61707865; to[i + 1] ^= a1 + 0x3320646e; to[i + 2] ^= a2 + 0x79622d32; to[i + 3] ^= a3 + 0x6b206574;
    to[i + 4] ^= b0 + k[0]; to[i + 5] ^= b1 + k[1]; to[i + 6] ^= b2 + k[2]; to[i + 7] ^= b3 + k[3];
    to[i + 8] ^= c0 + k[4]; to[i + 9] ^= c1 + k[5]; to[i + 10] ^= c2 + k[6]; to[i + 11] ^= c3 + k[7];
    to[i + 12] ^= d0 + counter + b; to[i + 13] ^= d1 + n[0]; to[i + 14] ^= d2 + n[1]; to[i + 15] ^= d3 + n[2];
  }
  const rest = new Uint8Array(last.buffer);
  for (let i = whole * 64; i < data.length; i++) data[i] ^= rest[i & 63];
}

/** Poly1305 of some parts, each filled up with zeros to a multiple of 16. In six limbs of 22 bits:
    their products and sums stay below 2^53, where numbers are exact. */
function poly(key, parts) {
  const M = 0x3fffff, D = 1 / 0x400000;
  const limbs = (t0, t1, t2, t3) => [t0 & M, (t0 >>> 22 | t1 << 10) & M, (t1 >>> 12 | t2 << 20) & M, t2 >>> 2 & M, (t2 >>> 24 | t3 << 8) & M, t3 >>> 14];
  const w = new Uint32Array(key.slice().buffer);
  const [r0, r1, r2, r3, r4, r5] = limbs(w[0] & 0x0fffffff, w[1] & 0x0ffffffc, w[2] & 0x0ffffffc, w[3] & 0x0ffffffc);
  // (2^132 is 20 here)
  const s1 = 20 * r1, s2 = 20 * r2, s3 = 20 * r3, s4 = 20 * r4, s5 = 20 * r5;
  let h0 = 0, h1 = 0, h2 = 0, h3 = 0, h4 = 0, h5 = 0;
  const blocks = m => {
    for (let i = 0; i < m.length; i += 4) {
      const t0 = m[i], t1 = m[i + 1], t2 = m[i + 2], t3 = m[i + 3];
      h0 += t0 & M; h1 += (t0 >>> 22 | t1 << 10) & M; h2 += (t1 >>> 12 | t2 << 20) & M;
      h3 += t2 >>> 2 & M; h4 += (t2 >>> 24 | t3 << 8) & M; h5 += (t3 >>> 14) + 0x40000;
      let d0 = h0 * r0 + h1 * s5 + h2 * s4 + h3 * s3 + h4 * s2 + h5 * s1;
      let d1 = h0 * r1 + h1 * r0 + h2 * s5 + h3 * s4 + h4 * s3 + h5 * s2;
      let d2 = h0 * r2 + h1 * r1 + h2 * r0 + h3 * s5 + h4 * s4 + h5 * s3;
      let d3 = h0 * r3 + h1 * r2 + h2 * r1 + h3 * r0 + h4 * s5 + h5 * s4;
      let d4 = h0 * r4 + h1 * r3 + h2 * r2 + h3 * r1 + h4 * r0 + h5 * s5;
      let d5 = h0 * r5 + h1 * r4 + h2 * r3 + h3 * r2 + h4 * r1 + h5 * r0;
      let c = Math.floor(d0 * D); h0 = d0 - c * 0x400000; d1 += c;
      c = Math.floor(d1 * D); h1 = d1 - c * 0x400000; d2 += c;
      c = Math.floor(d2 * D); h2 = d2 - c * 0x400000; d3 += c;
      c = Math.floor(d3 * D); h3 = d3 - c * 0x400000; d4 += c;
      c = Math.floor(d4 * D); h4 = d4 - c * 0x400000; d5 += c;
      c = Math.floor(d5 * D); h5 = d5 - c * 0x400000; h0 += c * 20;
      c = Math.floor(h0 * D); h0 -= c * 0x400000; h1 += c;
    }
  };
  for (const p of parts) {
    const whole = p.length >>> 4;
    blocks(new Uint32Array(p.buffer, p.byteOffset, whole * 4));
    if (p.length & 15) {
      const end = new Uint8Array(16);
      end.set(p.subarray(whole * 16));
      blocks(new Uint32Array(end.buffer));
    }
  }
  let h = 0n;
  [h0, h1, h2, h3, h4, h5].forEach((v, i) => { h += BigInt(v) << BigInt(22 * i); });
  h %= (1n << 130n) - 5n;
  w.subarray(4).forEach((v, i) => { h += BigInt(v) << BigInt(32 * i); });
  return Uint8Array.from({ length: 16 }, (_, i) => Number(h >> BigInt(8 * i) & 255n));
}

function tag(key, nonce, about, data) {
  const once = new Uint8Array(32);
  chacha(key, nonce, 0, once);
  return poly(once, [about, data, new Uint8Array(new Uint32Array([about.length, 0, data.length, 0]).buffer)]);
}

/** A message is a nonce (12 bytes), what is encrypted, and its tag (16 bytes). `all` holds the
    plain text at its place already. `about` is not sent, but both must mean the same by it. */
function seal(key, about, all, nonce = crypto.getRandomValues(new Uint8Array(12))) {
  const data = all.subarray(12, all.length - 16);
  all.set(nonce);
  chacha(key, nonce, 1, data);
  all.set(tag(key, nonce, about, data), all.length - 16);
  return all;
}

/** The plain text of a message, or an error when anything in it was changed. */
function open(key, about, all) {
  if (all.length < 28) throw new Error("short");
  const nonce = all.slice(0, 12), data = all.subarray(12, all.length - 16);
  const good = tag(key, nonce, about, data);
  if (good.reduce((d, v, i) => d | v ^ all[all.length - 16 + i], 0)) throw new Error("changed");
  chacha(key, nonce, 1, data);
  return data;
}

/** The key in an address. */
function keyOf(hash) {
  const text = hash.replace(/^#/, "");
  if (!/^[\w-]{43}$/.test(text)) return null;
  return Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), c => c.charCodeAt(0));
}

/** Questions to the computer and its answers: some JSON, and perhaps bytes behind it. */
class Line {
  constructor(key, piece, base = "") {
    Object.assign(this, { key, piece, base });
  }

  async once(what, bytes) {
    const words = new TextEncoder().encode(JSON.stringify(what));
    const all = new Uint8Array(12 + 4 + words.length + bytes.length + 16);
    new DataView(all.buffer).setUint32(12, words.length, true);
    all.set(words, 16);
    all.set(bytes, 16 + words.length);
    seal(this.key, new TextEncoder().encode("phone"), all);
    const nonce = all.slice(0, 12), stop = new AbortController(), late = setTimeout(() => stop.abort(), 40000);
    try {
      const r = await fetch(this.base + "do", { method: "POST", body: all, signal: stop.signal });
      if (!r.ok) throw Object.assign(new Error("refused"), { final: true });
      // (an answer is only good for the question it belongs to)
      const about = new Uint8Array(20);
      about.set(new TextEncoder().encode("computer"));
      about.set(nonce, 8);
      const got = open(this.key, about, new Uint8Array(await r.arrayBuffer()));
      const long = new DataView(got.buffer, got.byteOffset).getUint32(0, true);
      const said = JSON.parse(new TextDecoder().decode(got.subarray(4, 4 + long)));
      if (said.error) throw Object.assign(new Error(said.error), { final: true });
      return { said, bytes: got.subarray(4 + long) };
    } finally {
      clearTimeout(late);
    }
  }

  /** Wireless networks have gaps: ask up to four times. */
  async ask(what, bytes = new Uint8Array(0)) {
    for (let n = 1; ; n++) {
      try {
        return await this.once(what, bytes);
      } catch (e) {
        if (e.final || n === 4) throw e;
        await new Promise(r => setTimeout(r, 400 * n));
      }
    }
  }

  async give(file, told) {
    const { said } = await this.ask({ do: "new", name: file.name, size: file.size });
    for (let n = 0; n * this.piece < file.size; n++) {
      const part = file.slice(n * this.piece, (n + 1) * this.piece);
      await this.ask({ do: "piece", id: said.id, n }, new Uint8Array(await part.arrayBuffer()));
      told(Math.min(1, (n + 1) * this.piece / file.size));
    }
  }

  async take(i, told) {
    const { said } = await this.ask({ do: "take", file: i }), parts = [];
    for (let n = 0; n * this.piece < said.size; n++) {
      // (one by one: a browser can put them aside on its disk)
      parts.push(new Blob([(await this.ask({ do: "get", id: said.id, n })).bytes]));
      told(Math.min(1, (n + 1) * this.piece / said.size));
    }
    return new Blob(parts, { type: "application/octet-stream" });
  }
}
