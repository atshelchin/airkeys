// Typed data and personal messages for an EVM account to sign (PROTOCOL §10), from the web app's
// side. Typed data is read as strictly as the phone reads it (the same rules, the same refusals)
// and hashed here too, so the page shows the digits the phone will show; the request is built
// from what was read; the phone's reply is checked: the same id, the digest this page computed,
// a signature that recovers to the account. The phone computes the digest again and signs only
// its own.
import { keccak_256 } from '@noble/hashes/sha3.js';
import { secp256k1 } from '@noble/curves/secp256k1.js';
import { hex } from '@scure/base';
import { evmChecksum } from './addresses';
import { MAX_MESSAGE, VERSION, type Account } from './protocol';
import { t } from './i18n/index.svelte';

/** The most types `types` may hold, the most members a struct may have, the deepest a message
 * may nest (each struct and each array dimension counts one), the longest name (§10.3). */
export const MAX_TYPES = 64;
export const MAX_MEMBERS = 128;
export const MAX_DEPTH = 16;
const MAX_NAME = 64;

export const SAFE_TX_TYPE =
	'SafeTx(address to,uint256 value,bytes data,uint8 operation,uint256 safeTxGas,uint256 baseGas,uint256 gasPrice,address gasToken,address refundReceiver,uint256 nonce)';
export const SAFE_DOMAIN_TYPE = 'EIP712Domain(uint256 chainId,address verifyingContract)';
const DOMAIN = 'EIP712Domain';
const DOMAIN_MEMBERS: [string, string][] = [
	['name', 'string'],
	['version', 'string'],
	['chainId', 'uint256'],
	['verifyingContract', 'address'],
	['salt', 'bytes32']
];

class Refused extends Error {}
function refuse(message: string): never {
	throw new Refused(message);
}

const utf8 = new TextEncoder();
const isObject = (v: unknown): v is Record<string, unknown> =>
	typeof v === 'object' && v !== null && !Array.isArray(v);
const has = (o: object, k: string) => Object.prototype.hasOwnProperty.call(o, k);

// ------------------------------------------------------------------ JSON, read strictly

const LONE_SURROGATE = /[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/;

/** JSON text as the phone reads a request: no object with a member twice, no number but an
 * integer (no fraction, no exponent, no -0), no string with half of a UTF-16 pair. JSON.parse
 * keeps the last of two members and reads 1.0 as 1; the phone refuses both. */
export function strictJson(text: string): unknown {
	let i = 0;
	const fail = (): never => refuse(t.sign.notJson);
	const space = () => {
		while (i < text.length && ' \t\n\r'.includes(text[i])) i++;
	};
	const string = (): string => {
		const start = i;
		i++;
		while (i < text.length && text[i] !== '"') i += text[i] === '\\' ? 2 : 1;
		if (i >= text.length) fail();
		i++;
		let s: string;
		try {
			s = JSON.parse(text.slice(start, i)) as string;
		} catch {
			return fail();
		}
		if (LONE_SURROGATE.test(s)) refuse(t.sign.surrogate);
		return s;
	};
	const value = (depth: number): void => {
		if (depth > 128) fail();
		space();
		const c = text[i];
		if (c === '{' || c === '[') {
			i++;
			const keys = new Set<string>();
			space();
			if (text[i] === (c === '{' ? '}' : ']')) {
				i++;
				return;
			}
			for (;;) {
				space();
				if (c === '{') {
					if (text[i] !== '"') fail();
					const key = string();
					if (keys.has(key)) refuse(t.sign.twice(key));
					keys.add(key);
					space();
					if (text[i++] !== ':') fail();
				}
				value(depth + 1);
				space();
				if (text[i] === ',') {
					i++;
					continue;
				}
				if (text[i++] !== (c === '{' ? '}' : ']')) fail();
				return;
			}
		}
		if (c === '"') {
			string();
			return;
		}
		const number = /^-?(?:0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?/.exec(text.slice(i, i + 400));
		if (number) {
			if (number[1] || number[2] || /^-0(?![0-9])/.test(number[0])) refuse(t.sign.notInteger);
			i += number[0].length;
			return;
		}
		for (const word of ['true', 'false', 'null'])
			if (text.startsWith(word, i)) {
				i += word.length;
				return;
			}
		fail();
	};
	value(0);
	space();
	if (i !== text.length) fail();
	try {
		return JSON.parse(text);
	} catch {
		return fail();
	}
}

// ------------------------------------------------------------------ types

type Base =
	| { k: 'uint' | 'int'; bits: number }
	| { k: 'bool' | 'address' | 'string' | 'bytes' }
	| { k: 'fixed'; n: number }
	| { k: 'struct'; i: number };
interface Ty {
	base: Base;
	/** Innermost first: `T[2][]` is `[2, null]`. */
	dims: (number | null)[];
}
interface Member {
	name: string;
	ty: Ty;
	written: string;
}
interface Struct {
	name: string;
	members: Member[];
}
/** A value checked against its type: a word, the contents of a string or bytes, a list, a struct. */
type Val = { w: Uint8Array } | { s: string } | { b: Uint8Array } | { l: Val[] } | { o: Val[] };

function sized(digits: string, min: number, max: number, step: number): number | null {
	if (!/^[1-9][0-9]*$/.test(digits)) return null;
	const n = Number(digits);
	return n >= min && n <= max && n % step === 0 ? n : null;
}

/** An atomic type's name (§10.3). */
function atomic(name: string): Base | null {
	if (name === 'bool' || name === 'address' || name === 'string' || name === 'bytes')
		return { k: name };
	let n: number | null;
	if (name.startsWith('uint'))
		return (n = sized(name.slice(4), 8, 256, 8)) ? { k: 'uint', bits: n } : null;
	if (name.startsWith('int'))
		return (n = sized(name.slice(3), 8, 256, 8)) ? { k: 'int', bits: n } : null;
	if (name.startsWith('bytes'))
		return (n = sized(name.slice(5), 1, 32, 1)) ? { k: 'fixed', n } : null;
	return null;
}

/** Names a struct may not take: atomic types, and what reads as a type with a size. */
const reserved = (name: string) =>
	atomic(name) !== null ||
	name === 'function' ||
	['uint', 'int', 'bytes', 'byte', 'fixed', 'ufixed'].some(
		(p) => name.startsWith(p) && (name.length === p.length || /[0-9]/.test(name[p.length]))
	);

const identifier = (s: string) => s.length <= MAX_NAME && /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(s);

// ------------------------------------------------------------------ values

const TWO_256 = 1n << 256n;

function word(v: bigint): Uint8Array {
	return hex.decode((v < 0n ? v + TWO_256 : v).toString(16).padStart(64, '0'));
}

/** `uintN` / `intN` (§10.3): a JSON integer up to 2⁵³ − 1 either way, a decimal string (a minus
 * for intN only, no leading zero, never -0), or 0x and 1 to 64 hex digits (never negative). */
function integer(v: unknown, signed: boolean, bits: number, path: string): Uint8Array {
	const ty = `${signed ? 'int' : 'uint'}${bits}`;
	let n: bigint;
	if (typeof v === 'number') {
		if (!Number.isSafeInteger(v) || Object.is(v, -0)) refuse(t.sign.badValue(path, ty));
		n = BigInt(v);
	} else if (typeof v === 'string' && v.startsWith('0x')) {
		if (!/^0x[0-9a-fA-F]{1,64}$/.test(v)) refuse(t.sign.badValue(path, ty));
		n = BigInt(v);
	} else if (typeof v === 'string') {
		if (!/^-?(?:0|[1-9][0-9]{0,77})$/.test(v) || v === '-0') refuse(t.sign.badValue(path, ty));
		n = BigInt(v);
	} else return refuse(t.sign.badValue(path, ty));
	const fits = signed
		? n >= -(1n << BigInt(bits - 1)) && n < 1n << BigInt(bits - 1)
		: n >= 0n && n < 1n << BigInt(bits);
	if (!fits) refuse(t.sign.range(path, ty));
	return word(n);
}

const hexBytes = (v: unknown): Uint8Array | null =>
	typeof v === 'string' && /^0x(?:[0-9a-fA-F]{2})*$/.test(v)
		? hex.decode(v.slice(2).toLowerCase())
		: null;

// ------------------------------------------------------------------ typed data

/** A Safe transaction's fields, as the typed data states them. */
export interface SafeTx {
	to: string;
	value: bigint;
	data: Uint8Array;
	operation: number;
	gasPrice: bigint;
	refundReceiver: string;
	nonce: bigint;
}

/** Typed data that passed every check, and its digest. */
export interface TypedData {
	digest: Uint8Array;
	domainSeparator: Uint8Array;
	messageHash: Uint8Array;
	primaryType: string;
	domain: {
		name?: string;
		version?: string;
		chainId?: bigint;
		verifyingContract?: string;
		salt?: string;
	};
	/** Set when this is exactly a Safe transaction: SafeTx's whole type, under a Safe's domain. */
	safe: SafeTx | null;
	/** The typed data as it was read. */
	json: Record<string, unknown>;
}

/** Exactly the members `names`: none missing, none other. */
function exactly(o: unknown, names: string[], path: string): Record<string, unknown> {
	if (!isObject(o)) refuse(t.sign.notObject(path));
	const extra = Object.keys(o).find((k) => !names.includes(k));
	if (extra !== undefined) refuse(t.sign.unknown(path, extra));
	const missing = names.find((n) => !has(o, n));
	if (missing !== undefined) refuse(t.sign.missing(path, missing));
	return o;
}

/** Reads `typedData` (PROTOCOL §10.3) and computes its digest, as the phone does. */
export function readTypedData(json: unknown): TypedData {
	const top = exactly(json, ['types', 'primaryType', 'domain', 'message'], 'typedData');
	const types = top.types;
	if (!isObject(types)) refuse(t.sign.notObject('typedData.types'));
	const names = Object.keys(types);
	if (names.length > MAX_TYPES) refuse(t.sign.tooMany);
	for (const n of names) if (!identifier(n) || reserved(n)) refuse(t.sign.typeName(n));

	const structs: Struct[] = names.map((name) => {
		const list = types[name];
		const path = `typedData.types.${name}`;
		if (!Array.isArray(list)) refuse(t.sign.notObject(path));
		if (list.length > MAX_MEMBERS) refuse(t.sign.tooMany);
		const members: Member[] = [];
		list.forEach((m, k) => {
			const at = `${path}[${k}]`;
			const f = exactly(m, ['name', 'type'], at);
			if (typeof f.name !== 'string' || !identifier(f.name))
				refuse(t.sign.memberName(String(f.name)));
			if (typeof f.type !== 'string') refuse(t.sign.unresolved(String(f.type), at));
			if (members.some((x) => x.name === f.name)) refuse(t.sign.memberTwice(name, f.name));
			members.push({ name: f.name, ty: memberType(f.type, names, at), written: f.type });
		});
		return { name, members };
	});
	const domainType = names.indexOf(DOMAIN);
	if (domainType < 0) refuse(t.sign.noDomainType);
	if (typeof top.primaryType !== 'string') refuse(t.sign.notObject('typedData.primaryType'));
	if (top.primaryType === DOMAIN) refuse(t.sign.primaryDomain);
	const primary = names.indexOf(top.primaryType);
	if (primary < 0) refuse(t.sign.noPrimary(top.primaryType));

	// the domain: EIP-712's members, in its order
	let next = 0;
	for (const m of structs[domainType].members) {
		const k = DOMAIN_MEMBERS.slice(next).findIndex(([n]) => n === m.name);
		if (k < 0 || DOMAIN_MEMBERS[next + k][1] !== m.written) refuse(t.sign.domainMembers);
		next += k + 1;
	}
	// no struct contains itself; every type is used; the depth
	const marks: (number | 'open' | undefined)[] = [];
	const visit = (s: number): number => {
		const m = marks[s];
		if (m === 'open') refuse(t.sign.recursive(structs[s].name));
		if (typeof m === 'number') return m;
		marks[s] = 'open';
		let deepest = 0;
		for (const x of structs[s].members) {
			const inner = x.ty.base.k === 'struct' ? visit(x.ty.base.i) : 0;
			deepest = Math.max(deepest, inner + x.ty.dims.length);
		}
		return (marks[s] = deepest + 1);
	};
	const depth = visit(primary);
	if (depth > MAX_DEPTH) refuse(t.sign.tooDeep(depth, MAX_DEPTH));
	const unused = structs.findIndex((_, s) => s !== domainType && marks[s] === undefined);
	if (unused >= 0) refuse(t.sign.unused(structs[unused].name));

	const value = (ty: Ty, dims: number, v: unknown, path: string): Val => {
		if (dims > 0) {
			if (!Array.isArray(v)) refuse(t.sign.badValue(path, 'array'));
			const k = ty.dims[dims - 1];
			if (k !== null && v.length !== k) refuse(t.sign.length(path, k));
			return { l: v.map((x, i) => value(ty, dims - 1, x, `${path}[${i}]`)) };
		}
		const b = ty.base;
		switch (b.k) {
			case 'struct':
				return { o: struct(b.i, v, path) };
			case 'uint':
			case 'int':
				return { w: integer(v, b.k === 'int', b.bits, path) };
			case 'bool': {
				if (typeof v !== 'boolean') refuse(t.sign.badValue(path, 'bool'));
				const w = new Uint8Array(32);
				w[31] = v ? 1 : 0;
				return { w };
			}
			case 'string':
				if (typeof v !== 'string') refuse(t.sign.badValue(path, 'string'));
				return { s: v };
			case 'address': {
				if (typeof v !== 'string' || !/^0x[0-9a-fA-F]{40}$/.test(v))
					refuse(t.sign.badValue(path, 'address'));
				// lower case or checksummed: capitals carry no checksum
				if (v !== v.toLowerCase() && v !== evmChecksum(v)) refuse(t.sign.badValue(path, 'address'));
				const w = new Uint8Array(32);
				w.set(hex.decode(v.slice(2).toLowerCase()), 12);
				return { w };
			}
			case 'bytes': {
				const bytes = hexBytes(v);
				if (!bytes) refuse(t.sign.badValue(path, 'bytes'));
				return { b: bytes };
			}
			case 'fixed': {
				const bytes = hexBytes(v);
				if (!bytes || bytes.length !== b.n) refuse(t.sign.badValue(path, `bytes${b.n}`));
				const w = new Uint8Array(32);
				w.set(bytes);
				return { w };
			}
		}
	};
	const struct = (s: number, v: unknown, path: string): Val[] => {
		const o = exactly(
			v,
			structs[s].members.map((m) => m.name),
			path
		);
		return structs[s].members.map((m) =>
			value(m.ty, m.ty.dims.length, o[m.name], `${path}.${m.name}`)
		);
	};
	const domain = struct(domainType, top.domain, 'typedData.domain');
	const message = struct(primary, top.message, 'typedData.message');

	const encodeType = (s: number): string => {
		const found = new Set<number>();
		const pending = [s];
		while (pending.length) {
			for (const m of structs[pending.pop()!].members) {
				const b = m.ty.base;
				if (b.k === 'struct' && b.i !== s && !found.has(b.i)) {
					found.add(b.i);
					pending.push(b.i);
				}
			}
		}
		const deps = [...found].sort((a, b) => (structs[a].name < structs[b].name ? -1 : 1));
		return [s, ...deps]
			.map(
				(i) =>
					`${structs[i].name}(${structs[i].members.map((m) => `${m.written} ${m.name}`).join(',')})`
			)
			.join('');
	};
	const typeHashes = structs.map((_, s) => keccak_256(utf8.encode(encodeType(s))));
	const encode = (ty: Ty, v: Val): Uint8Array => {
		if ('w' in v) return v.w;
		if ('s' in v) return keccak_256(utf8.encode(v.s));
		if ('b' in v) return keccak_256(v.b);
		if ('l' in v) return keccak_256(concat(v.l.map((x) => encode(ty, x))));
		return hashStruct((ty.base as { i: number }).i, v.o);
	};
	const hashStruct = (s: number, vals: Val[]): Uint8Array =>
		keccak_256(concat([typeHashes[s], ...structs[s].members.map((m, k) => encode(m.ty, vals[k]))]));
	const domainSeparator = hashStruct(domainType, domain);
	const messageHash = hashStruct(primary, message);
	const digest = keccak_256(concat([Uint8Array.of(0x19, 0x01), domainSeparator, messageHash]));

	const words = (vals: Val[], s: number) => (name: string) => {
		const k = structs[s].members.findIndex((m) => m.name === name);
		return k < 0 ? undefined : vals[k];
	};
	const d = words(domain, domainType);
	const big = (v: Val | undefined) => (v && 'w' in v ? BigInt(`0x${hex.encode(v.w)}`) : undefined);
	const addr = (v: Val | undefined) =>
		v && 'w' in v ? evmChecksum(`0x${hex.encode(v.w.slice(12))}`) : undefined;
	const name = d('name');
	const version = d('version');
	const salt = d('salt');
	const out: TypedData = {
		digest,
		domainSeparator,
		messageHash,
		primaryType: top.primaryType,
		domain: {
			...(name && 's' in name ? { name: name.s } : {}),
			...(version && 's' in version ? { version: version.s } : {}),
			...(d('chainId') ? { chainId: big(d('chainId')) } : {}),
			...(d('verifyingContract') ? { verifyingContract: addr(d('verifyingContract')) } : {}),
			...(salt && 'w' in salt ? { salt: `0x${hex.encode(salt.w)}` } : {})
		},
		safe: null,
		json: top
	};
	if (encodeType(primary) === SAFE_TX_TYPE && encodeType(domainType) === SAFE_DOMAIN_TYPE) {
		const m = words(message, primary);
		const data = m('data');
		out.safe = {
			to: addr(m('to'))!,
			value: big(m('value'))!,
			data: data && 'b' in data ? data.b : new Uint8Array(),
			operation: Number(big(m('operation'))),
			gasPrice: big(m('gasPrice'))!,
			refundReceiver: addr(m('refundReceiver'))!,
			nonce: big(m('nonce'))!
		};
	}
	return out;
}

/** A member's type: an atomic type or a struct of `types`, then `[]` or `[k]` (k from 1). */
function memberType(written: string, names: string[], path: string): Ty {
	const m = /^([A-Za-z_$][A-Za-z0-9_$]*)((?:\[(?:[1-9][0-9]*)?\])*)$/.exec(written);
	if (!m) refuse(t.sign.unresolved(written, path));
	if (m[1] === DOMAIN) refuse(t.sign.domainInside(path));
	const base: Base | null =
		atomic(m[1]) ?? (names.includes(m[1]) ? { k: 'struct', i: names.indexOf(m[1]) } : null);
	if (!base) refuse(t.sign.unresolved(written, path));
	const dims = [...m[2].matchAll(/\[([0-9]*)\]/g)].map((d) => (d[1] ? Number(d[1]) : null));
	if (dims.some((d) => d !== null && d > 0xffffffff)) refuse(t.sign.unresolved(written, path));
	return { base, dims };
}

function concat(parts: Uint8Array[]): Uint8Array {
	const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
	let at = 0;
	for (const p of parts) {
		out.set(p, at);
		at += p.length;
	}
	return out;
}

// ------------------------------------------------------------------ messages

/** EIP-191 (`personal_sign`): keccak256 of "\x19Ethereum Signed Message:\n", the length, the bytes. */
export function messageDigest(bytes: Uint8Array): Uint8Array {
	return keccak_256(concat([utf8.encode(`\x19Ethereum Signed Message:\n${bytes.length}`), bytes]));
}

/** The digits to compare: the first 4 bytes of the digest, as 8 lowercase hex digits. */
export const digits = (digest: Uint8Array) => hex.encode(digest.subarray(0, 4));

// ------------------------------------------------------------------ requests and replies

export type Payload = { typedData: TypedData } | { message: Uint8Array };

export const payloadDigest = (p: Payload) =>
	'typedData' in p ? p.typedData.digest : messageDigest(p.message);

export interface EvmSignRequest {
	airkeys: 1;
	type: 'evm-sign';
	id: string;
	from: { index: number; address: string };
	typedData?: Record<string, unknown>;
	message?: string;
}

/** The request for `payload`, signed by `from` (PROTOCOL §10.1). */
export function evmSignRequest(id: string, from: Account, payload: Payload): EvmSignRequest {
	return {
		airkeys: 1,
		type: 'evm-sign',
		id,
		from: { index: from.index, address: from.address },
		...('typedData' in payload
			? { typedData: payload.typedData.json }
			: { message: `0x${hex.encode(payload.message)}` })
	};
}

const ID = /^[A-Za-z0-9_-]{1,64}$/;

/** A request as the phone reads it (§10.1), short of the wallet's own check of `from`. */
export function readEvmSignRequest(text: string): {
	id: string;
	from: { index: number; address: string };
	payload: Payload;
} {
	if (utf8.encode(text).length > MAX_MESSAGE) refuse(t.protocol.tooLarge);
	const v = strictJson(text);
	if (!isObject(v) || typeof v.airkeys !== 'number') refuse(t.protocol.notAirkeys);
	if (v.airkeys !== VERSION) refuse(t.protocol.version(v.airkeys, VERSION));
	if (v.type !== 'evm-sign') refuse(t.protocol.badType(String(v.type)));
	for (const [k, x] of Object.entries(v)) {
		if (!['airkeys', 'type', 'id', 'from', 'typedData', 'message'].includes(k))
			refuse(t.protocol.unknownField.message(k));
		if (x === null) refuse(t.sign.badValue(k, 'null'));
	}
	if (typeof v.id !== 'string' || !ID.test(v.id)) refuse(t.sign.badValue('id', 'id'));
	const from = v.from;
	if (
		!isObject(from) ||
		Object.keys(from).length !== 2 ||
		!Number.isInteger(from.index) ||
		(from.index as number) < 0 ||
		(from.index as number) > 0xffffffff ||
		typeof from.address !== 'string'
	)
		refuse(t.sign.badValue('from', 'from'));
	if (has(v, 'typedData') && has(v, 'message')) refuse(t.sign.bothPayloads);
	let payload: Payload;
	if (has(v, 'typedData')) payload = { typedData: readTypedData(v.typedData) };
	else if (has(v, 'message')) {
		if (typeof v.message !== 'string' || !/^0x(?:[0-9a-f]{2})+$/.test(v.message))
			refuse(t.sign.badValue('message', 'hex'));
		payload = { message: hex.decode(v.message.slice(2)) };
	} else return refuse(t.sign.noPayload);
	return { id: v.id, from: { index: from.index as number, address: from.address }, payload };
}

export interface EvmSigned {
	id: string;
	address: string;
	digest: string;
	signature: string;
}

/** The phone's `evm-signed` reply (§10.2), read strictly. */
export function readEvmSigned(bytes: Uint8Array): EvmSigned {
	if (bytes.length > MAX_MESSAGE) refuse(t.protocol.tooLarge);
	let text: string;
	try {
		text = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
	} catch {
		return refuse(t.protocol.notAirkeys);
	}
	const v = strictJson(text);
	if (!isObject(v) || typeof v.airkeys !== 'number') refuse(t.protocol.notAirkeys);
	if (v.airkeys !== VERSION) refuse(t.protocol.version(v.airkeys, VERSION));
	if (v.type !== 'evm-signed') refuse(t.sign.notReply);
	const keys = ['airkeys', 'type', 'id', 'address', 'digest', 'signature'];
	const extra = Object.keys(v).find((k) => !keys.includes(k));
	if (extra) refuse(t.protocol.unknownField.message(extra));
	if (
		typeof v.id !== 'string' ||
		!ID.test(v.id) ||
		typeof v.address !== 'string' ||
		!/^0x[0-9a-fA-F]{40}$/.test(v.address) ||
		typeof v.digest !== 'string' ||
		!/^0x[0-9a-f]{64}$/.test(v.digest) ||
		typeof v.signature !== 'string' ||
		!/^0x[0-9a-f]{130}$/.test(v.signature)
	)
		refuse(t.sign.notReply);
	return { id: v.id, address: v.address, digest: v.digest, signature: v.signature };
}

/** The address whose key made a 65-byte signature (`v` 27 or 28, low s) over `digest`, or null. */
export function recover(digest: Uint8Array, signature: Uint8Array): string | null {
	const v = signature[64];
	if (signature.length !== 65 || (v !== 27 && v !== 28)) return null;
	try {
		const sig = secp256k1.Signature.fromBytes(signature.subarray(0, 64), 'compact');
		if (sig.hasHighS()) return null;
		const point = sig.addRecoveryBit(v - 27).recoverPublicKey(digest);
		return evmChecksum(
			`0x${hex.encode(keccak_256(point.toBytes(false).subarray(1)).subarray(12))}`
		);
	} catch {
		return null;
	}
}

/** Checks the phone's reply against the request this page made: the same id, the same account,
 * the digest this page computed, and a signature that recovers to the account. Returns the
 * signature to use. */
export function checkEvmSigned(
	reply: EvmSigned,
	request: EvmSignRequest,
	digest: Uint8Array
): string {
	if (reply.id !== request.id) refuse(t.sign.otherRequest);
	if (reply.address !== request.from.address) refuse(t.sign.otherAccount);
	if (reply.digest !== `0x${hex.encode(digest)}`) refuse(t.sign.otherDigest);
	if (recover(digest, hex.decode(reply.signature.slice(2))) !== request.from.address)
		refuse(t.sign.badSignature);
	return reply.signature;
}

// ------------------------------------------------------------------ what a person pastes

/** Typed data as pasted: the object itself, or that object written as a JSON string (as
 * eth_signTypedData_v4's second parameter often is). */
export function readPastedTypedData(text: string): TypedData {
	let v = strictJson(text.trim());
	if (typeof v === 'string') v = strictJson(v);
	return readTypedData(v);
}

/** A message as typed: `0x` and hex digits are its bytes; anything else is text, in UTF-8. */
export function readPastedMessage(text: string): { bytes: Uint8Array; hex: boolean } {
	if (/^0x(?:[0-9a-fA-F]{2})+$/.test(text))
		return { bytes: hex.decode(text.slice(2).toLowerCase()), hex: true };
	return { bytes: utf8.encode(text), hex: false };
}
