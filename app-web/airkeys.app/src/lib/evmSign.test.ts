// The web app's reading and hashing of typed data and messages (PROTOCOL §10) against the
// phone's test vectors: the same digests, the same refusals, the same request bytes; and the
// checks it makes of the phone's reply.
import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import { hex } from '@scure/base';
import {
	checkEvmSigned,
	digits,
	evmSignRequest,
	payloadDigest,
	readEvmSignRequest,
	readEvmSigned,
	readPastedMessage,
	readPastedTypedData,
	recover,
	strictJson
} from './evmSign';

interface Vector {
	name: string;
	request: string;
	digest: string;
	digits: string;
	signature: string;
	reply: string;
	phone: Record<string, string | number>;
}
const vectors = JSON.parse(
	readFileSync('../../core/wallet/tests/data/evm-sign-vectors.json', 'utf8')
) as {
	account: { index: number; address: string };
	valid: Vector[];
	refused: { name: string; why: string; stage: string; request: string }[];
};
const account = { network: 'evm' as const, ...vectors.account };
const bytes = (s: string) => new TextEncoder().encode(s);

describe('typed data and messages, as the phone reads them', () => {
	it('gives every digest of the vectors, and their request bytes', () => {
		expect(vectors.valid.length).toBe(16);
		for (const v of vectors.valid) {
			const r = readEvmSignRequest(v.request);
			const digest = payloadDigest(r.payload);
			expect(`0x${hex.encode(digest)}`, v.name).toBe(v.digest);
			expect(digits(digest), v.name).toBe(v.digits);
			// built again from what was read: the same bytes
			expect(JSON.stringify(evmSignRequest(r.id, account, r.payload)), v.name).toBe(v.request);
			if ('typedData' in r.payload) {
				const td = r.payload.typedData;
				expect(td.safe ? 'safe' : 'typedData', v.name).toBe(v.phone.kind);
				expect(td.primaryType).toBe(v.phone.primaryType);
				expect(td.domain.name).toBe(v.phone.domainName);
				expect(td.domain.chainId?.toString()).toBe(v.phone.chainId);
				expect(td.domain.verifyingContract).toBe(v.phone.verifyingContract);
				if (td.safe) {
					expect(td.safe.to).toBe(v.phone.to);
					expect(td.safe.value.toString()).toBe(v.phone.value);
					expect(td.safe.operation).toBe(v.phone.operation);
					expect(td.safe.data.length).toBe(v.phone.dataBytes);
				}
			} else expect(v.phone.kind).toBe('message');
		}
	});

	it('refuses every request the phone refuses when it reads it', () => {
		for (const x of vectors.refused) {
			if (x.stage === 'message')
				expect(() => readEvmSignRequest(x.request), `${x.name}: ${x.why}`).toThrow();
			// the wallet's own check: the phone's, against what it derives
			else expect(() => readEvmSignRequest(x.request), x.name).not.toThrow();
		}
	});

	it('reads JSON as strictly as the phone', () => {
		expect(strictJson('{"a":[1,-2,"x",true,null,{}]}')).toEqual({
			a: [1, -2, 'x', true, null, {}]
		});
		for (const bad of [
			'{"a":1,"a":2}',
			'[1.0]',
			'[1e3]',
			'[-0]',
			'["\\ud800"]',
			'{"a":1',
			'[1] x',
			''
		]) {
			expect(() => strictJson(bad), bad).toThrow();
		}
		expect(strictJson('"\\ud83d\\ude80"')).toBe('🚀');
	});
});

describe('what a person pastes', () => {
	const safe = vectors.valid.find((v) => v.name === 'safeTokenTransfer')!;
	const typed = JSON.parse(safe.request).typedData;

	it('takes typed data as an object, or as that object in a string', () => {
		for (const text of [JSON.stringify(typed, null, 2), JSON.stringify(JSON.stringify(typed))]) {
			expect(`0x${hex.encode(readPastedTypedData(text).digest)}`).toBe(safe.digest);
		}
		expect(() => readPastedTypedData('{"types":{}}')).toThrow();
	});

	it('takes a message as text, or as 0x and hex', () => {
		expect(readPastedMessage('Hello from Airkeys')).toEqual({
			bytes: bytes('Hello from Airkeys'),
			hex: false
		});
		expect(readPastedMessage('0xDEADbeef')).toEqual({ bytes: hex.decode('deadbeef'), hex: true });
		expect(readPastedMessage('0x123').hex).toBe(false);
		const text = vectors.valid.find((v) => v.name === 'messageText')!;
		const { bytes: b } = readPastedMessage('Hello from Airkeys');
		expect(`0x${hex.encode(payloadDigest({ message: b }))}`).toBe(text.digest);
	});
});

describe("the phone's reply", () => {
	const v = vectors.valid.find((x) => x.name === 'safeMultiSend')!;
	const read = readEvmSignRequest(v.request);
	const request = evmSignRequest(read.id, account, read.payload);
	const digest = payloadDigest(read.payload);

	it('is checked and gives the signature', () => {
		const reply = readEvmSigned(bytes(v.reply));
		expect(checkEvmSigned(reply, request, digest)).toBe(v.signature);
		for (const x of vectors.valid)
			expect(recover(hex.decode(x.digest.slice(2)), hex.decode(x.signature.slice(2))), x.name).toBe(
				account.address
			);
	});

	it('is refused when it answers another request, digest or account', () => {
		const reply = readEvmSigned(bytes(v.reply));
		expect(() => checkEvmSigned({ ...reply, id: 'other' }, request, digest)).toThrow(
			/another request/
		);
		const other = vectors.valid.find((x) => x.name === 'mail')!;
		expect(() => checkEvmSigned({ ...reply, digest: other.digest }, request, digest)).toThrow(
			/another digest/
		);
		expect(() =>
			checkEvmSigned(
				{ ...reply, address: '0xEA373B5359e70C7fE76d048fdfe435f6b910Ccd8' },
				request,
				digest
			)
		).toThrow(/another account/);
		// another signature: the mail's, over another digest
		expect(() => checkEvmSigned({ ...reply, signature: other.signature }, request, digest)).toThrow(
			/does not recover/
		);
		// v not 27 or 28; high s
		const sig = hex.decode(v.signature.slice(2));
		const v0 = Uint8Array.from(sig);
		v0[64] = 0;
		expect(recover(digest, v0)).toBeNull();
	});

	it('is read strictly', () => {
		const json = JSON.parse(v.reply);
		for (const bad of [
			{ ...json, extra: 1 },
			{ ...json, type: 'signed' },
			{ ...json, signature: json.signature.toUpperCase() },
			{ ...json, digest: json.digest.slice(0, 10) }
		])
			expect(() => readEvmSigned(bytes(JSON.stringify(bad)))).toThrow();
		expect(() => readEvmSigned(bytes(v.reply.replace('"id"', '"id":"x","id"')))).toThrow();
	});
});
