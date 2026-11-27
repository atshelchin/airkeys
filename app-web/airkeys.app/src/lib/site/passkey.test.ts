import { describe, expect, it } from 'vitest';
import { readFileSync, existsSync } from 'node:fs';
import { en, zh, example, developerLinks, mark } from './passkey';

/** The shape of a value: arrays by length, objects by keys, strings as "s". */
function shape(v: unknown): unknown {
	if (Array.isArray(v)) return v.map(shape);
	if (v && typeof v === 'object')
		return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, shape(x)]));
	return typeof v;
}

const root = '../..';
const read = (path: string) => readFileSync(`${root}/${path}`, 'utf8');
const vectors = JSON.parse(read(developerLinks.vectors)) as {
	passkeys: { nickname: string; mark: string }[];
	exchanges: Record<string, { phoneShows: string; clientDataHash: string }>;
};

/** GitHub's anchor for a Markdown heading. */
const anchor = (heading: string) =>
	heading
		.toLowerCase()
		.replace(/[^\p{L}\p{N} _-]/gu, '')
		.replace(/ /g, '-');

describe('the passkey page', () => {
	it('says the same things in English and Chinese', () => {
		expect(shape(zh)).toEqual(shape(en));
	});

	it('exists in both languages, where the landing page links to it', () => {
		expect(existsSync('src/routes/passkey/+page.svelte')).toBe(true);
		expect(existsSync('src/routes/zh/passkey/+page.svelte')).toBe(true);
		const landing = readFileSync('src/lib/site/Landing.svelte', 'utf8');
		expect(landing).toContain('href="passkey/"');
	});

	it('shows the marks of the test vectors (PROTOCOL §9.1)', () => {
		const marks = Object.fromEntries(vectors.passkeys.map((p) => [p.nickname, p.mark]));
		for (const c of [en, zh]) {
			for (const row of c.nickname.rows) {
				expect(marks[row.nickname], row.nickname).toBeDefined();
				expect(mark(row.nickname)).toBe(marks[row.nickname]);
			}
		}
		// the drawing's line: the vectors' one-passkey exchange, on an illustrative site
		const one = vectors.exchanges.getOneCredential;
		expect(one.phoneShows).toBe(
			`localhost · ${mark(example.nickname)} · ${one.clientDataHash.slice(0, 8)}`
		);
		expect(example.digits).toBe(one.clientDataHash.slice(0, 8));
		// a typo gives another key: the two nicknames' marks differ
		expect(mark(en.nickname.rows[0].nickname)).not.toBe(mark(en.nickname.rows[1].nickname));
	});

	it('quotes the phone in its own words', () => {
		// every word on the passkey screen is the core's (core/app/src/app.rs, text!("en", "zh"))
		const core = read('core/app/src/app.rs');
		for (const c of [en, zh]) {
			for (const [key, words] of Object.entries(c.scene.phone)) {
				expect(core, `${c.lang} ${key}`).toContain(`"${words}"`);
			}
		}
		// the home screen's button that opens the camera (the Android shell's label)
		const shell = read('app-android/Airkeys/app/src/main/java/app/airkeys/ui/Screens.kt');
		expect(shell).toContain('tr("Scan request", "扫描请求")');
		expect(en.scene.steps[1]).toContain('Scan request');
		expect(zh.scene.steps[1]).toContain('扫描请求');
		// the nickname rule, as the phone's hint gives it
		expect(core).toContain('1 to 32 letters a–z and digits 0–9 (capitals become small letters)');
		expect(core).toContain('1 到 32 个字母 a–z 和数字 0–9（大写字母会变成小写）');
	});

	it('points developers at the protocol section and the vectors', () => {
		const [file, hash] = developerLinks.protocol.split('#');
		const headings = read(file)
			.split('\n')
			.filter((l) => l.startsWith('## '))
			.map((l) => anchor(l.slice(3)));
		expect(headings).toContain(hash);
		expect(existsSync(`${root}/${developerLinks.vectors}`)).toBe(true);
	});

	// What the page says the phone does, each kept true by a test of the core: the claim, the
	// file and the test.
	const claims: [string, string, string][] = [
		[
			'Nothing is stored; the same nickname gives the same key (and mark)',
			'core/wallet/src/passkey_vectors.rs',
			'every_passkey_of_the_vectors'
		],
		[
			'A typo is another valid key: the phone signs with what is typed',
			'core/app/tests/flows.rs',
			'passkey_sign_in_types_the_nickname'
		],
		[
			'The same line on both, site · mark · digits; hold to sign',
			'core/app/tests/flows.rs',
			'passkey_one_credential_named_is_confirmed'
		],
		[
			'A false page cannot get the key, or anything of your accounts',
			'core/wallet/src/passkey_vectors.rs',
			'a_passkey_reply_carries_no_secret'
		],
		[
			'Each signature names its site (SHA-256 of the rpId in authenticatorData)',
			'core/wallet/src/passkey_vectors.rs',
			'the_four_exchanges_byte_for_byte'
		]
	];
	for (const [claim, file, test] of claims) {
		it(`says only what a test checks: ${claim}`, () => {
			expect(read(file)).toMatch(new RegExp(`fn ${test}\\(`));
		});
	}
});
