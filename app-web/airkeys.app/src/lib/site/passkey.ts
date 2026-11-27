/** Everything the passkey page says (/passkey/, /zh/passkey/). Facts come from docs/PROTOCOL.md §9;
 *  the phone's words are the core's (core/app/src/app.rs), and passkey.test.ts keeps them so. */

import { sha256 } from '@noble/hashes/sha2.js';
import { released } from './site';

/** A nickname's mark: the first 8 hex digits of SHA-256 of its ASCII bytes (PROTOCOL §9.1). */
export function mark(nickname: string): string {
	const h = sha256(new TextEncoder().encode(nickname));
	return Array.from(h.subarray(0, 4), (b) => b.toString(16).padStart(2, '0')).join('');
}

export interface PasskeyContent {
	lang: 'en' | 'zh';
	meta: { title: string; description: string };
	nav: { home: string; app: string; other: string };
	hero: { eyebrow: string; title: string; lead: string; button: string; note: string };
	/** The drawing of one signing: the page, the phone, and the steps their numbers point to. */
	scene: {
		label: string;
		page: string;
		/** The phone's passkey screen, in the core's words, letter for letter (straight quotes too). */
		phone: { title: string; statement: string; compareHint: string; hold: string; reject: string };
		steps: string[];
	};
	nickname: {
		title: string;
		phrase: string;
		nickname: string;
		passkey: string;
		stored: string;
		/** Nicknames of the test vectors and what each shows. */
		rows: { nickname: string; note: string }[];
		mark: string;
		rule: string;
	};
	/** Who can do what with a passkey: each row a party, what it can and cannot do. */
	cautions: {
		title: string;
		head: [string, string, string];
		rows: [string, string, string][];
		advice: string;
	};
	developers: { text: string; protocol: string; vectors: string };
	footer: { protocol: string; terms: string; privacy: string; license: string };
}

/** The drawing's signing: a site and the start of what is signed, illustrations as in PROTOCOL
 *  §9.2, and the passkey of a nickname of the test vectors, whose mark the line shows. */
export const example = { site: 'example.com', nickname: 'alice', digits: 'f86398f8' };

/** Where developers read on: the protocol's section and the test vectors, files in the repository. */
export const developerLinks = {
	protocol: 'docs/PROTOCOL.md#9--passkeys--signthis-page--phone',
	vectors: 'core/wallet/tests/data/signthis-airkeys-vectors.json'
};

export const en: PasskeyContent = {
	lang: 'en',
	meta: {
		title: 'Airkeys as a passkey: your offline phone as a security key',
		description:
			'To a SignThis signing page, the offline Airkeys phone is a security key, like a YubiKey, reached by camera instead of USB. Passkeys are computed from your recovery phrase and a nickname; nothing is stored.'
	},
	nav: { home: 'Airkeys', app: 'Web companion', other: '中文' },
	hero: {
		eyebrow: 'Passkey mode',
		title: 'Your offline phone, as a security key.',
		lead: 'To a SignThis signing page, Airkeys is a passkey, like a YubiKey. No cable: each films the other’s code.',
		button: 'Download for Android',
		note: released
			? 'In the Airkeys app for Android. Free.'
			: 'In the Airkeys app for Android. Free. The first release is in preparation.'
	},
	scene: {
		label: 'One signing',
		page: 'SignThis page',
		phone: {
			title: 'Sign with a passkey',
			statement:
				'This signs something this phone cannot read. It trusts the SignThis page you are looking at, like a security key: check what that page shows before you sign.',
			compareHint:
				"The page shows the same line: the site, the passkey's mark and the start of what is signed. Check that they match.",
			hold: 'Hold to sign',
			reject: 'Reject'
		},
		steps: [
			'The page shows a code.',
			'Scan request: the phone films it.',
			'The same line on both: site · mark · digits.',
			'Hold to sign.',
			'The page films the phone’s reply.'
		]
	},
	nickname: {
		title: 'Computed, never kept',
		phrase: 'Recovery phrase',
		nickname: 'Nickname',
		passkey: 'Passkey',
		stored:
			'Nothing is stored. The same nickname gives the same key again, on any phone with your phrase.',
		rows: [
			{ nickname: 'alice', note: 'The same key and mark, every time.' },
			{ nickname: 'alice2', note: 'A typo is another valid key, with another mark.' }
		],
		mark: 'The mark comes from the nickname alone. Know yours: it is how you spot a typo.',
		rule: '1 to 32 letters a–z and digits 0–9. Capitals become small letters.'
	},
	cautions: {
		title: 'Before you use it',
		head: ['Who', 'Can', 'Cannot'],
		rows: [
			[
				'A false SignThis page',
				'Ask for a signature for any site it names.',
				'Get the key, or anything of your accounts.'
			],
			[
				'Two sites given the same nickname',
				'Tell that it is the same passkey.',
				'Use a signature made for the other: each names its site.'
			],
			[
				'Someone who guesses your nickname',
				'Work out its credential id and mark.',
				'Work out the key: that takes your recovery phrase.'
			]
		],
		advice:
			'Read the site on the phone before you hold, and use a SignThis page you trust. Sites that should not see the same key get different nicknames.'
	},
	developers: {
		text: 'For developers: the messages, the keys and every byte.',
		protocol: 'Protocol §9',
		vectors: 'Test vectors'
	},
	footer: {
		protocol: 'Protocol',
		terms: 'Terms of Service',
		privacy: 'Privacy Policy',
		license: 'Open source under the MIT License.'
	}
};

export const zh: PasskeyContent = {
	lang: 'zh',
	meta: {
		title: 'Airkeys 通行密钥：把断网的手机当安全密钥',
		description:
			'对 SignThis 签名页面来说，断网的 Airkeys 手机就是一把安全密钥，和 YubiKey 一样，只是用摄像头代替 USB。通行密钥由助记词和昵称算出，什么都不存。'
	},
	nav: { home: 'Airkeys', app: '网页助手', other: 'English' },
	hero: {
		eyebrow: '通行密钥模式',
		// a line may break only after the comma (h1 keeps CJK words whole)
		title: '断网的手机，​就是你的安全密钥。',
		lead: '对 SignThis 签名页面来说，Airkeys 是一把通行密钥，和 YubiKey 一样。不用连线：两边互相拍对方的动态码。',
		button: '下载 Android 版',
		note: released
			? '就在 Airkeys Android 版里。免费。'
			: '就在 Airkeys Android 版里。免费。首个版本正在准备中。'
	},
	scene: {
		label: '一次签名',
		page: 'SignThis 页面',
		phone: {
			title: '用通行密钥签名',
			statement:
				'这会签名这部手机读不懂的内容。它信任你正在看的 SignThis 页面，就像一把安全密钥：签名前请先看清那个页面显示的内容。',
			compareHint: '页面上显示同样的一行：网站、通行密钥的标记和所签内容的开头。请核对两者一致。',
			hold: '按住签名',
			reject: '拒绝'
		},
		steps: [
			'页面显示动态码。',
			'点“扫描请求”，手机拍下它。',
			'两边同一行：网站 · 标记 · 数字。',
			'按住签名。',
			'页面拍下手机的回复。'
		]
	},
	nickname: {
		title: '算出来，不保存',
		phrase: '助记词',
		nickname: '昵称',
		passkey: '通行密钥',
		stored: '什么都不存。同一个昵称，在任何装有你助记词的手机上，都算出同一把密钥。',
		rows: [
			{ nickname: 'alice', note: '每次都是同一把密钥、同一个标记。' },
			{ nickname: 'alice2', note: '打错也是一把有效的密钥，标记不同。' }
		],
		mark: '标记只由昵称决定。记住你的标记，打错了一眼就能看出来。',
		rule: '1 到 32 个字母 a–z 和数字 0–9，大写字母会变成小写。'
	},
	cautions: {
		title: '使用前要知道',
		head: ['谁', '能做到', '做不到'],
		rows: [
			['假的 SignThis 页面', '为它报出的任何网站索要签名。', '拿到密钥，或你账户的任何信息。'],
			[
				'用了同一个昵称的两个网站',
				'看出这是同一个通行密钥。',
				'拿对方的签名来用：每个签名都写明了它的网站。'
			],
			['猜中你昵称的人', '算出它的凭据 id 和标记。', '算出密钥：那需要你的助记词。']
		],
		advice:
			'按住之前，先看清手机上的网站，并使用你信任的 SignThis 页面。不想被看出是同一把密钥的网站，用不同的昵称。'
	},
	developers: {
		text: '开发者：消息、密钥和每一个字节。',
		protocol: '协议第 9 节',
		vectors: '测试向量'
	},
	footer: {
		protocol: '协议',
		terms: '服务条款',
		privacy: '隐私政策',
		license: '以 MIT 许可证开源。'
	}
};
