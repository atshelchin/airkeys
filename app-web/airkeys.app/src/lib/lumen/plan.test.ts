// The web app's code: the grid it plans in a window (the reference sender's at its low density,
// whatever the message's size and the speed), each speed's rate, and that every planned stream
// reads back whole.
import { describe, expect, it } from 'vitest';
import { Receiver, Sender, preparePayload } from 'lumen-code/src/core/transfer.js';
import { MAX_DIM, MIN_DIM } from 'lumen-code/src/core/layout.js';
import { ECC, MODE, SPEEDS, bytesPerFrame, fps, full } from './plan';

// a laptop's window, 1440 × 800 CSS px at 2×, under a line of text and a row of buttons (0.25 mm
// a CSS pixel, the reference sender's estimate); a phone's browser, 390 × 844 at 3× (0.165 mm)
const LAPTOP = [1440, 706, 2, 0.25] as const;
const PHONE = [390, 710, 3, 0.165] as const;
const AREAS: (typeof LAPTOP | typeof PHONE)[] = [LAPTOP, PHONE];

const encode = (s: string) => new TextEncoder().encode(s);
const reply = encode(
	JSON.stringify({
		airkeys: 1,
		type: 'sign',
		id: 'flow-1',
		network: 'evm',
		chainId: 8453,
		from: { index: 0, address: '0xF23521DE6e2B111B384c1308b3c59Acc7Bf5e158' },
		txs: [{ to: { index: 1 }, amount: '300000000000000000', nonce: 5, gas: 21000 }]
	})
);
/** About 1 MiB (PROTOCOL §2.6) of hex that compresses to about half. */
function large(): Uint8Array {
	let seed = 0x9e3779b9;
	const hex: string[] = [];
	for (let i = 0; i < (1 << 19) - 16; i++) {
		seed ^= seed << 13;
		seed ^= seed >>> 17;
		seed ^= seed << 5;
		hex.push((seed & 255).toString(16).padStart(2, '0'));
	}
	return encode(`{"airkeys":1,"data":"${hex.join('')}"}`);
}

/** Plays a stream into a receiver until the message is whole: the frames it took. */
async function readBack(bytes: Uint8Array, X: number, Y: number): Promise<number> {
	const prepared = await preparePayload(bytes, 'airkeys-sign.json');
	const tx = new Sender(prepared, { mode: MODE, ecc: ECC, X, Y, tid: 7 });
	const rx = new Receiver();
	for (let n = 1; n < 5000; n++) {
		for (const p of tx.nextPackets()) await rx.push(p);
		const done = await rx.tryFinish();
		if (done) {
			expect(done.bytes).toEqual(bytes);
			return n;
		}
	}
	throw new Error('not read');
}

describe('code speeds', () => {
	it('play at the refresh rate or a whole fraction of it', () => {
		const at = (hz: number) => SPEEDS.map((s) => +fps(s, hz).toFixed(2));
		expect(at(60)).toEqual([12, 20, 30]);
		expect(at(90)).toEqual([11.25, 18, 30]);
		expect(at(120)).toEqual([12, 20, 30]);
		expect(at(144)).toEqual([12, 18, 28.8]);
		expect(at(59.94)).toEqual([11.99, 19.98, 29.97]);
		expect(at(30)).toEqual([10, 15, 30]);
		expect(at(0)).toEqual([12, 20, 30]);
	});

	it('the grid is the reference sender’s at its low density, the same at every speed', () => {
		const got: Record<string, unknown> = {};
		for (const [w, h, dpr, mm] of AREAS) {
			const g = full(w, h, dpr, mm);
			// whole device pixels a cell, inside the area, within Lumen's limits
			expect((g.X + 4) * g.s).toBeLessThanOrEqual(w * dpr);
			expect((g.Y + 4) * g.s).toBeLessThanOrEqual(h * dpr);
			for (const d of [g.X, g.Y]) expect(d >= MIN_DIM && d <= MAX_DIM).toBe(true);
			expect(Math.max(g.X, g.Y)).toBeLessThanOrEqual(2.4 * Math.min(g.X, g.Y));
			got[w] = [g.X, g.Y, g.s, ...SPEEDS.map((s) => bytesPerFrame(g.X, g.Y) * fps(s, 60))];
		}
		// the grid, device pixels a cell, and each speed's raw rate (file bytes a frame × frames a
		// second) at 60 Hz
		expect(got).toEqual({
			1440: [234, 111, 12, 59400, 99000, 148500],
			390: [59, 112, 18, 14184, 23640, 35460]
		});
	});

	it('every planned stream reads back whole, a short message within a few frames', async () => {
		for (const bytes of [reply, large()]) {
			for (const [w, h, dpr, mm] of AREAS) {
				const g = full(w, h, dpr, mm);
				const frames = await readBack(bytes, g.X, g.Y);
				if (bytes === reply) expect(frames).toBe(1);
			}
		}
	}, 120_000);
});
