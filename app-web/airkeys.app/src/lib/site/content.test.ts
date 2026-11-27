import { describe, expect, it } from 'vitest';
import { en, zh } from './content';
import { android } from './site';

/** The shape of a value: arrays by length, objects by keys, strings as "s". */
function shape(v: unknown): unknown {
	if (Array.isArray(v)) return v.map(shape);
	if (v && typeof v === 'object')
		return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, shape(x)]));
	return typeof v;
}

describe('the landing page', () => {
	it('says the same things in English and Chinese', () => {
		expect(shape(zh)).toEqual(shape(en));
	});

	it('downloads the file a release attaches', async () => {
		const { readFileSync } = await import('node:fs');
		const workflow = readFileSync('../../.github/workflows/release.yml', 'utf8');
		const file = android.download.split('/').pop()!;
		expect(workflow).toContain(`out/${file} `);
	});

	it('links to repository files that exist', async () => {
		const { existsSync } = await import('node:fs');
		const paths = [en, zh].flatMap((c) => [
			c.download.build.guide,
			...c.open.items.flatMap((i) => (i.link ? [i.link.path] : []))
		]);
		for (const p of paths) expect(existsSync(`../../${p.split('#')[0]}`), p).toBe(true);
	});
});

// Each protection the landing page names, and the tests of the core that keep it true: a
// regression test for each (docs/DESIGN.md, "The protections airkeys.app names").
const PROTECTIONS: Record<string, [string, string][]> = {
	'Enforced air gap': [['core/app/tests/flows.rs', 'protection_enforced_air_gap']],
	'Nothing stored': [['core/app/tests/flows.rs', 'protection_nothing_stored']],
	'Clear signing': [['core/app/tests/flows.rs', 'protection_clear_signing']],
	'Transactions built by the phone': [
		['core/app/tests/flows.rs', 'protection_transactions_built_by_the_phone'],
		['core/wallet/src/protections.rs', 'transactions_are_built_by_the_phone'],
		['core/wallet/src/protections.rs', 'nothing_is_signed_as_given'],
		// blind signing, apart: its own screen, saying so
		['core/app/tests/flows.rs', 'evm_sign_a_safe_transaction']
	],
	'Readable codes': [
		['core/app/tests/flows.rs', 'protection_readable_codes'],
		['core/wallet/src/protections.rs', 'an_accounts_code_carries_no_key_public_or_private'],
		['core/wallet/src/protections.rs', 'a_signed_reply_carries_no_private_key'],
		['core/wallet/src/protections.rs', 'an_evm_signed_reply_carries_no_private_key']
	],
	'Private screens': [['core/app/tests/flows.rs', 'protection_private_screens']]
};

describe('the protections', () => {
	it('each have a test of the core', async () => {
		const { readFileSync } = await import('node:fs');
		expect(en.features.items.map((i) => i.title).sort()).toEqual(Object.keys(PROTECTIONS).sort());
		for (const [title, tests] of Object.entries(PROTECTIONS))
			for (const [file, test] of tests)
				expect(readFileSync(`../../${file}`, 'utf8'), `${title}: ${test}`).toMatch(
					new RegExp(`fn ${test}\\(`)
				);
	});

	it('say that blind signing is apart, and where to read it', () => {
		for (const c of [en, zh]) {
			const built = c.features.items[3];
			expect(built.text).toContain('Elume');
			expect(built.text).toContain('Safe');
		}
	});
});

describe('the terms and the privacy policy', () => {
	it('say the same things in English and Chinese', async () => {
		const legal = await import('./legal');
		expect(shape(legal.zh)).toEqual(shape(legal.en));
	});
});
