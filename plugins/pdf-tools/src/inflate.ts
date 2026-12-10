/** Pure-JS bounded RFC 1950/1951 Inflate and PNG predictor decoder (Box-safe). */

const MAX_INFLATE_BYTES = 32 * 1024 * 1024;
const MAX_DEFLATE_BLOCKS = 65_536;

const LENGTH_BASE = [
  3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
  131, 163, 195, 227, 258,
];
const LENGTH_EXTRA = [
  0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE = [
  1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
  2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA = [
  0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
  13,
];
const CL_ORDER = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

interface HuffmanTable {
  readonly counts: Int32Array;
  readonly symbols: Int32Array;
}

class BitReader {
  private readonly data: Uint8Array;
  bytePos: number;
  private bitBuf = 0;
  private bitCount = 0;

  constructor(data: Uint8Array, startByte = 0) {
    this.data = data;
    this.bytePos = startByte;
  }

  readBits(n: number): number {
    while (this.bitCount < n) {
      if (this.bytePos >= this.data.length) {
        throw new Error("Unexpected end of compressed stream");
      }
      this.bitBuf |= this.data[this.bytePos]! << this.bitCount;
      this.bytePos += 1;
      this.bitCount += 8;
    }
    const val = this.bitBuf & ((1 << n) - 1);
    this.bitBuf >>>= n;
    this.bitCount -= n;
    return val;
  }

  alignToByte(): void {
    this.bitBuf = 0;
    this.bitCount = 0;
  }

  readUint16LE(): number {
    this.alignToByte();
    if (this.bytePos + 2 > this.data.length) {
      throw new Error("Unexpected end of stored deflate block");
    }
    const lo = this.data[this.bytePos]!;
    const hi = this.data[this.bytePos + 1]!;
    this.bytePos += 2;
    return lo | (hi << 8);
  }

  readBytes(len: number): Uint8Array {
    if (this.bytePos + len > this.data.length) {
      throw new Error("Truncated stored deflate block");
    }
    const slice = this.data.subarray(this.bytePos, this.bytePos + len);
    this.bytePos += len;
    return slice;
  }
}

function buildHuffman(lengths: readonly number[], numSymbols: number): HuffmanTable {
  const counts = new Int32Array(16);
  for (let i = 0; i < numSymbols; i += 1) {
    const len = lengths[i] ?? 0;
    if (len > 0 && len < 16) {
      counts[len] = (counts[len] ?? 0) + 1;
    }
  }
  const offsets = new Int32Array(16);
  let left = 1;
  let sum = 0;
  for (let bits = 1; bits <= 15; bits += 1) {
    const count = counts[bits]!;
    left = (left << 1) - count;
    if (left < 0) {
      throw new Error("Over-subscribed Huffman code lengths in deflate stream");
    }
    offsets[bits] = sum;
    sum += count;
  }
  const symbols = new Int32Array(numSymbols);
  for (let sym = 0; sym < numSymbols; sym += 1) {
    const len = lengths[sym] ?? 0;
    if (len !== 0) {
      const idx = offsets[len]!;
      offsets[len] = idx + 1;
      symbols[idx] = sym;
    }
  }
  return { counts, symbols };
}

function decodeSymbol(reader: BitReader, table: HuffmanTable): number {
  let code = 0;
  let first = 0;
  let index = 0;
  for (let len = 1; len <= 15; len += 1) {
    code |= reader.readBits(1);
    const count = table.counts[len]!;
    if (code - count < first) {
      return table.symbols[index + (code - first)]!;
    }
    index += count;
    first += count;
    first <<= 1;
    code <<= 1;
  }
  throw new Error("Invalid Huffman code in deflate stream");
}

function buildFixedLitLen(): HuffmanTable {
  const lengths = new Array<number>(288);
  for (let i = 0; i <= 143; i += 1) lengths[i] = 8;
  for (let i = 144; i <= 255; i += 1) lengths[i] = 9;
  for (let i = 256; i <= 279; i += 1) lengths[i] = 7;
  for (let i = 280; i <= 287; i += 1) lengths[i] = 8;
  return buildHuffman(lengths, 288);
}

function buildFixedDist(): HuffmanTable {
  const lengths = new Array<number>(32).fill(5);
  return buildHuffman(lengths, 32);
}

const FIXED_LIT = buildFixedLitLen();
const FIXED_DIST = buildFixedDist();

function decodeDynamicTables(reader: BitReader): { litLen: HuffmanTable; dist: HuffmanTable } {
  const hlit = reader.readBits(5) + 257;
  const hdist = reader.readBits(5) + 1;
  if (hlit > 286 || hdist > 30) {
    throw new Error("Invalid dynamic Huffman table sizes");
  }
  const hclen = reader.readBits(4) + 4;
  const clLengths = new Array<number>(19).fill(0);
  for (let i = 0; i < hclen; i += 1) {
    clLengths[CL_ORDER[i]!] = reader.readBits(3);
  }
  const clTable = buildHuffman(clLengths, 19);

  const total = hlit + hdist;
  const lengths = new Array<number>(total).fill(0);
  let idx = 0;
  while (idx < total) {
    const sym = decodeSymbol(reader, clTable);
    if (sym < 16) {
      lengths[idx] = sym;
      idx += 1;
    } else if (sym === 16) {
      if (idx === 0) throw new Error("Invalid repeat in deflate header");
      const prev = lengths[idx - 1]!;
      const rep = 3 + reader.readBits(2);
      if (idx + rep > total) throw new Error("Huffman code length repeat overflows table");
      for (let r = 0; r < rep; r += 1) {
        lengths[idx++] = prev;
      }
    } else if (sym === 17) {
      const rep = 3 + reader.readBits(3);
      if (idx + rep > total) throw new Error("Huffman code length repeat overflows table");
      for (let r = 0; r < rep; r += 1) {
        lengths[idx++] = 0;
      }
    } else {
      const rep = 11 + reader.readBits(7);
      if (idx + rep > total) throw new Error("Huffman code length repeat overflows table");
      for (let r = 0; r < rep; r += 1) {
        lengths[idx++] = 0;
      }
    }
  }
  return {
    litLen: buildHuffman(lengths.slice(0, hlit), hlit),
    dist: buildHuffman(lengths.slice(hlit), hdist),
  };
}

/** Decompresses a zlib-wrapped (RFC 1950) or raw deflate (RFC 1951) payload. */
export function inflateZlib(input: Uint8Array): Uint8Array {
  if (input.length === 0) {
    return new Uint8Array(0);
  }

  let start = 0;
  if (input.length >= 2) {
    const cmf = input[0]!;
    const flg = input[1]!;
    if ((cmf & 0x0f) === 8 && ((cmf << 8) | flg) % 31 === 0) {
      start = 2;
      if ((flg & 0x20) !== 0) {
        start += 4;
      }
    }
  }

  const reader = new BitReader(input, start);
  let out = new Uint8Array(Math.min(Math.max(input.length * 4, 1024), MAX_INFLATE_BYTES));
  let outLen = 0;

  const ensureCap = (extra: number): void => {
    const needed = outLen + extra;
    if (needed > MAX_INFLATE_BYTES) {
      throw new Error("Decompressed stream exceeds 32 MiB limit");
    }
    if (needed <= out.length) return;
    let nextLen = out.length * 2;
    while (nextLen < needed) nextLen *= 2;
    const grown = new Uint8Array(Math.min(nextLen, MAX_INFLATE_BYTES));
    grown.set(out.subarray(0, outLen));
    out = grown;
  };

  let blockCount = 0;
  let isFinal = 0;
  while (isFinal === 0) {
    blockCount += 1;
    if (blockCount > MAX_DEFLATE_BLOCKS) {
      throw new Error("Deflate stream exceeds maximum block count");
    }
    isFinal = reader.readBits(1);
    const btype = reader.readBits(2);

    if (btype === 0) {
      const len = reader.readUint16LE();
      const nlen = reader.readUint16LE();
      if ((len ^ 0xffff) !== nlen) {
        throw new Error("Invalid stored block length");
      }
      const raw = reader.readBytes(len);
      ensureCap(len);
      out.set(raw, outLen);
      outLen += len;
    } else if (btype === 1 || btype === 2) {
      const tables =
        btype === 1 ? { litLen: FIXED_LIT, dist: FIXED_DIST } : decodeDynamicTables(reader);
      while (true) {
        const sym = decodeSymbol(reader, tables.litLen);
        if (sym < 256) {
          ensureCap(1);
          out[outLen++] = sym;
        } else if (sym === 256) {
          break;
        } else {
          const lenIdx = sym - 257;
          if (lenIdx < 0 || lenIdx >= LENGTH_BASE.length) {
            throw new Error("Invalid length symbol");
          }
          const length = LENGTH_BASE[lenIdx]! + reader.readBits(LENGTH_EXTRA[lenIdx]!);
          const distSym = decodeSymbol(reader, tables.dist);
          if (distSym < 0 || distSym >= DIST_BASE.length) {
            throw new Error("Invalid distance symbol");
          }
          const distance = DIST_BASE[distSym]! + reader.readBits(DIST_EXTRA[distSym]!);
          if (distance > outLen) {
            throw new Error("Invalid back-reference distance");
          }
          ensureCap(length);
          for (let i = 0; i < length; i += 1) {
            out[outLen] = out[outLen - distance]!;
            outLen += 1;
          }
        }
      }
    } else {
      throw new Error("Invalid deflate block type");
    }
  }

  return out.subarray(0, outLen);
}

function paethPredictor(a: number, b: number, c: number): number {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  return pb <= pc ? b : c;
}

/** Reverses PDF PNG row predictors (`Predictor >= 10`) used in XRef/FlateDecode streams. */
export function undoPngPredictor(
  data: Uint8Array,
  predictor: number,
  columns: number,
  colors = 1,
  bitsPerComponent = 8,
): Uint8Array {
  if (predictor < 10) {
    return data;
  }
  if (!Number.isInteger(columns) || columns < 1 || columns > MAX_INFLATE_BYTES) {
    throw new Error("Invalid PNG predictor Columns");
  }
  if (!Number.isInteger(colors) || colors < 1 || colors > 4) {
    throw new Error("Invalid PNG predictor Colors");
  }
  if (
    bitsPerComponent !== 1 &&
    bitsPerComponent !== 2 &&
    bitsPerComponent !== 4 &&
    bitsPerComponent !== 8 &&
    bitsPerComponent !== 16
  ) {
    throw new Error("Invalid PNG predictor BitsPerComponent");
  }
  const bpp = Math.max(1, Math.ceil((colors * bitsPerComponent) / 8));
  const rowBytes = Math.max(1, Math.ceil((columns * colors * bitsPerComponent) / 8));
  const stride = rowBytes + 1;
  const rows = Math.floor(data.length / stride);
  const out = new Uint8Array(rows * rowBytes);

  for (let r = 0; r < rows; r += 1) {
    const filter = data[r * stride]!;
    if (filter > 4) {
      throw new Error(`Invalid PNG predictor filter byte ${filter}`);
    }
    const srcOff = r * stride + 1;
    const dstOff = r * rowBytes;
    const prevOff = (r - 1) * rowBytes;

    for (let i = 0; i < rowBytes; i += 1) {
      const raw = data[srcOff + i]!;
      const left = i >= bpp ? out[dstOff + i - bpp]! : 0;
      const up = r > 0 ? out[prevOff + i]! : 0;
      const upLeft = r > 0 && i >= bpp ? out[prevOff + i - bpp]! : 0;

      let recon = raw;
      if (filter === 1) recon = (raw + left) & 0xff;
      else if (filter === 2) recon = (raw + up) & 0xff;
      else if (filter === 3) recon = (raw + ((left + up) >> 1)) & 0xff;
      else if (filter === 4) recon = (raw + paethPredictor(left, up, upLeft)) & 0xff;
      out[dstOff + i] = recon;
    }
  }
  return out;
}
