/** Everything the landing page says, in English and Chinese. Facts come from docs/ and the READMEs. */

import { released } from './site';

/** The landing page's two languages. */
export type Route = '/' | '/zh/';

export interface Content {
	lang: 'en' | 'zh';
	htmlLang: string;
	path: Route;
	other: { path: Route; label: string; hreflang: string };
	meta: { title: string; description: string };
	nav: {
		how: string;
		security: string;
		download: string;
		faq: string;
		source: string;
		app: string;
	};
	hero: {
		eyebrow: string;
		title: string;
		lead: string;
		primary: string;
		secondary: string;
		note: string;
	};
	/** Phone screenshots in the hero: files in static/screens/. */
	shots: { src: string; alt: string }[];
	facts: string[];
	why: {
		title: string;
		lead: string;
		head: [string, string];
		/** The last row is Airkeys. */
		rows: [string, string][];
	};
	how: {
		title: string;
		flow: {
			phone: string;
			phoneNote: string;
			code: string;
			codeNote: string;
			web: string;
			webNote: string;
		};
		steps: { title: string; text: string }[];
	};
	bunker: { title: string; lead: string; points: { title: string; text: string }[]; alt: string };
	/** `note`: what Airkeys cannot do for you, under the protections. */
	/** tests: the link to what each protection's tests check */
	/** `passkey`: a link to the passkey page (/passkey/), under an item that names passkey mode. */
	features: {
		title: string;
		items: { title: string; text: string; passkey?: string }[];
		tests: string;
		note: string;
	};
	/** Who can do what: each row a party, what it can do and what it cannot ('' for nothing). */
	threats: { title: string; head: [string, string, string]; rows: [string, string, string][] };
	/** `evm` before the main chains' names, `more` after them ("{n}": how many others). */
	networks: { title: string; bitcoin: string; evm: string; more: string };
	web: {
		title: string;
		lead: string;
		points: string[];
		open: string;
		alt: string;
		/** The download button, then how to install it, around a link to the releases. */
		extension: string;
		install: string;
		releases: string;
		after: string;
	};
	platforms: { title: string; lead: string; android: string; caption: string };
	open: {
		title: string;
		/** `link.path` is a file in the repository, with an optional #anchor. */
		items: { title: string; text: string; link?: { label: string; path: string } }[];
		protocol: string;
		security: string;
		source: string;
	};
	/** The APK: how to install it with the phone offline, the download, its certificate. */
	download: {
		title: string;
		lead: string;
		steps: string[];
		button: string;
		checksum: string;
		certificate: string;
		soon: string;
		/** `guide` is a file in the repository, with an optional #anchor. */
		build: { label: string; guide: string };
	};
	faq: { title: string; items: { q: string; a: string; passkey?: string }[] };
	cta: { title: string; text: string; download: string; app: string };
	footer: {
		license: string;
		security: string;
		protocol: string;
		passkey: string;
		warning: string;
		terms: string;
		privacy: string;
	};
}

export const en: Content = {
	lang: 'en',
	htmlLang: 'en',
	path: '/',
	other: { path: '/zh/', label: '中文', hreflang: 'zh-Hans' },
	meta: {
		title: 'Airkeys: a cold wallet that shares addresses only',
		description:
			'Airkeys turns a spare offline Android phone into a cold wallet for Bitcoin, Ethereum and EVM chains. Your computer gets addresses; an account’s public key reaches it only when that account spends or signs. Open source.'
	},
	nav: {
		how: 'How it works',
		security: 'Security',
		download: 'Download',
		faq: 'FAQ',
		source: 'Source',
		app: 'Web companion'
	},
	hero: {
		eyebrow: 'Open source · Offline Android phone · Bitcoin & EVM',
		title: 'Your public keys stay hidden until you spend.',
		lead: 'A spare offline phone holds your recovery phrase in memory only, derives the private keys from it and signs. Your computer gets addresses; an account’s public key reaches it only in a transaction or signature that account made.',
		primary: 'Download for Android',
		secondary: 'How it works',
		note: released
			? 'Free. An APK for Android 8 or later, installed with the phone offline.'
			: 'Free, for Android 8 or later. The first release is in preparation.'
	},
	shots: [
		{ src: 'home.png', alt: 'An account’s Bitcoin and Ethereum addresses on the phone' },
		{ src: 'code.png', alt: 'The phone showing its accounts as an animated code' }
	],
	facts: ['Addresses only', 'Offline-only signer', 'Nothing stored', 'MIT licensed'],
	why: {
		title: 'Most cold wallets hand the computer your public keys',
		lead: 'A large enough quantum computer could work out a private key from its public key. Every wallet reveals an account’s key when that account spends; in their usual setups, most cold wallets also hand over the keys of accounts that never have.',
		head: ['Usual setup', 'What the computer receives'],
		rows: [
			['Ledger Live, Trezor Suite', 'An extended public key for each Bitcoin account'],
			['A hardware wallet in MetaMask', 'An extended public key: every account’s key'],
			['QR air-gapped wallets', 'Extended public keys, exported once'],
			['Airkeys', 'Addresses only']
		]
	},
	how: {
		title: 'How it works',
		flow: {
			phone: 'Offline phone',
			phoneNote: 'signs, stores nothing',
			code: 'Animated code',
			codeNote: 'one screen shows, the other reads',
			web: 'Web companion',
			webNote: 'balances, broadcast'
		},
		steps: [
			{
				title: 'Take a phone offline',
				text: 'Airplane mode on, Wi-Fi and Bluetooth off. Airkeys waits until it sees the phone offline.'
			},
			{
				title: 'Enter your phrase',
				text: 'Type it, with an optional passphrase, or scan a SeedQR (standard or compact). It stays in memory and is never saved.'
			},
			{
				title: 'Connect',
				text: 'The phone shows your addresses as a code; the web companion reads it.'
			},
			{
				title: 'Send',
				text: 'The web companion prepares a transfer; the phone shows every recipient, amount and fee, and signs when you hold the button.'
			}
		]
	},
	bunker: {
		title: 'Bunker mode',
		lead: 'Spending reveals an account’s key. Bunker mode, on by default, moves what is left to a fresh account in the same signing.',
		points: [
			{
				title: 'Bunker and Exposed',
				text: 'The web companion splits your total into funds behind keys never revealed and funds to move.'
			},
			{
				title: 'Or a plain cold wallet',
				text: 'Turn bunker mode off: a send moves only what you enter, and change stays on the account.'
			}
		],
		alt: 'The web companion’s total, split into Bunker and Exposed'
	},
	features: {
		title: 'Protections',
		items: [
			{
				title: 'Enforced air gap',
				text: 'While the phone sees a network, Wi-Fi, mobile data or Bluetooth on, it shows, scans and signs nothing.'
			},
			{
				title: 'Nothing stored',
				text: 'The phrase lives in memory until you close the wallet: no account, file or backup. The Android app has no internet permission.'
			},
			{
				title: 'Clear signing',
				text: 'For Bitcoin and EVM accounts, the phone builds every transaction from the request’s fields and shows each recipient, amount and fee before you hold to sign.'
			},
			{
				title: 'Transactions built by the phone',
				text: 'Bitcoin and EVM accounts sign only transactions the phone builds: Bitcoin spends, and native-coin or ERC-20 transfers. Never calldata, a raw transaction or a bare hash. Apart, and said so on the phone: an EVM account signs a Safe transaction, typed data or a message blind, to be read with Elume from the same code; and passkey mode signs for a SignThis page, with keys of its own.',
				passkey: 'Passkey mode'
			},
			{
				title: 'Readable codes',
				text: 'Both apps show the JSON each code carries, so you can check that no key crosses the gap.'
			},
			{
				title: 'Private screens',
				text: 'The phrase screens are hidden from screenshots, recordings and the app switcher, and keyboards are asked not to learn what you type.'
			}
		],
		tests: 'What the tests of each protection check',
		note: 'No third-party audit yet. Start with small amounts, on a phone you have reset.'
	},
	threats: {
		title: 'Who can do what',
		head: ['If someone has', 'They can', 'They cannot'],
		rows: [
			[
				'Your computer, or the web companion',
				'See your addresses and balances. Ask the phone for a transfer, or for a signature it cannot read, which the phone marks as such.',
				'Sign. Keep a recipient, amount or fee off the phone’s review. Learn the public key of an account that never spent or signed.'
			],
			[
				'Your phone, with the wallet closed',
				'',
				'Find your phrase or a key in Airkeys’ data: it stores none.'
			],
			[
				'Your phone, with the wallet open',
				'Sign anything, as you can: there is no PIN, and the wallet stays open in the background until you close it.',
				''
			],
			[
				'A quantum computer that breaks secp256k1',
				'Work out the private key of an account that has spent or signed: its public key can be read from what it signed, on chain and in the mempool.',
				'Work out the private key of an account that never spent or signed: only a hash of its public key is known.'
			],
			['Control of your phone’s system, or malware on it', 'Read the phrase as you type it.', ''],
			[
				'Your recovery phrase',
				'Everything, in any wallet. Airkeys neither creates nor keeps it: keeping it safe is up to you.',
				''
			]
		]
	},
	networks: {
		title: 'Networks',
		bitcoin:
			'P2WPKH accounts at m/65738275′/84′/0′/0′/0′/i′, every step hardened: the key stays hashed until it spends (a Taproot output shows it). Pays any address type; spends are replaceable (RBF).',
		evm: 'Accounts at m/65738275′/44′/60′/0′/0′/i′, every step hardened. EIP-1559 or legacy transfers of coins and about 300 listed tokens on',
		more: 'and {n} more, or any EVM chain you add.'
	},
	web: {
		title: 'The web companion',
		lead: 'A static site that reads balances, prepares transfers, takes a Safe transaction or a message for the phone to sign, and broadcasts what the phone signed. It never sees your phrase and cannot sign.',
		points: [
			'The endpoints you choose; the default public nodes see your addresses together',
			'No analytics or account, here or in the extension',
			'Totals split into Bunker and Exposed'
		],
		open: 'Open the web companion',
		alt: 'The web companion: balances, and a transfer shown to the phone as a code',
		extension: 'Download the browser extension',
		install:
			'For Chrome, Edge and Brave: unzip it, then Load unpacked in chrome://extensions. New versions and their SHA-256 are on the ',
		releases: 'releases page',
		after: '.'
	},
	platforms: {
		title: 'Android only',
		lead: 'An offline phone has to take its updates offline too. Android installs a signed APK from a file with every radio off, and accepts an update only with the same signing certificate. An iPhone gets its apps over the network, from the App Store, so there is no iPhone version.',
		android: 'Android 8 or later',
		caption: 'Tested on a Samsung Galaxy S22 and a Redmi K40.'
	},
	open: {
		title: 'Open source and recoverable',
		items: [
			{
				title: 'Recover without Airkeys',
				text: 'Bitcoin Core and Foundry find your funds from the phrase and the two documented paths.',
				link: { label: 'Recovery guide', path: 'docs/RECOVERY.md' }
			},
			{
				title: 'Checked independently',
				text: 'Signed transactions are mined by Bitcoin Core (regtest) and executed on an anvil fork of Ethereum mainnet.',
				link: { label: 'What is verified', path: 'docs/DESIGN.md#what-is-verified' }
			},
			{
				title: 'An open protocol',
				text: 'Every message is specified; a change old apps could misread gets a new version number.'
			}
		],
		protocol: 'Protocol',
		security: 'Security policy',
		source: 'Source code'
	},
	download: {
		title: 'Download',
		lead: 'Free, under the MIT License: one APK, signed with the Airkeys release key. It is in no app store.',
		steps: [
			'On a computer, download the APK and check its SHA-256 against the release page.',
			'On the phone, turn on Airplane mode and turn off Wi-Fi and Bluetooth.',
			'Copy the APK to the phone over USB and open it in Files, or run adb install -r airkeys-android.apk.',
			'An update installs the same way, over the app, after you close the wallet.'
		],
		button: 'Download the APK',
		checksum: 'SHA-256 and release notes',
		certificate: 'Signing certificate, SHA-256',
		soon: 'The first release is in preparation.',
		build: { label: 'Or build it from source', guide: 'README.md#build' }
	},
	faq: {
		title: 'Questions',
		items: [
			{
				q: 'What exactly does the phone sign?',
				a: 'Transactions it builds itself: Bitcoin spends from its own accounts, and native-coin or ERC-20 transfers on EVM chains. Any other transaction is refused: approvals, contract calls, raw transactions. Apart, an EVM account signs typed data or a message, such as a Safe transaction it approves as an owner: blind, as the phone says, with 8 digits to compare with Elume, which reads the same code. In passkey mode it is a security key for a SignThis page: it signs a hash it cannot read, with keys no account uses, and that page shows what is signed.',
				passkey: 'Passkey mode'
			},
			{
				q: 'Can an Airkeys account own a Safe?',
				a: 'Yes, as one owner of a multisig. The phone signs the Safe transaction blind: it shows the Safe, the recipient, the amount and whether it is a delegatecall, and 8 digits that Elume shows for the same code. Keep that account empty: a signature reveals its public key, as a transfer does.'
			},
			{
				q: 'Who sees my addresses?',
				a: 'The web companion, and the endpoints it reads from, which can tell they belong together. Point those at your own nodes to keep that to yourself.'
			},
			{
				q: 'Does Airkeys create my recovery phrase?',
				a: 'No. Bring a standard BIP-39 phrase of 12 to 24 words, with or without a passphrase.'
			},
			{
				q: 'Will other wallets show the same addresses?',
				a: 'No: the paths are Airkeys’ own. Tools that take a full hardened path find them, such as a Bitcoin Core descriptor or Foundry’s cast.'
			},
			{
				q: 'Is a quantum computer a real threat?',
				a: 'Not yet: no quantum computer today can break the keys Bitcoin and Ethereum use, and no one knows when one will. For funds held for years, hiding their public keys is a cheap precaution: sharing only addresses costs nothing, and bunker mode only the fees of moving.'
			},
			{
				q: 'How do I know my copy is genuine?',
				a: 'Check the APK’s signing certificate: apksigner verify --print-certs prints its SHA-256 digest, which must match the one under Download and in the README. Android then refuses an update signed with any other key, so only the first install needs the check.'
			}
		]
	},
	cta: {
		title: 'Airkeys for Android',
		text: released
			? 'Free. One APK, installed and updated with the phone offline.'
			: 'Free. The first release is in preparation.',
		download: 'Download the APK',
		app: 'Open the web companion'
	},
	footer: {
		license: 'Open source under the MIT License.',
		security: 'Report a vulnerability',
		protocol: 'Protocol',
		passkey: 'Passkeys',
		warning: 'Not audited by a third party.',
		terms: 'Terms of Service',
		privacy: 'Privacy Policy'
	}
};

export const zh: Content = {
	lang: 'zh',
	htmlLang: 'zh-Hans',
	path: '/zh/',
	other: { path: '/', label: 'English', hreflang: 'en' },
	meta: {
		title: 'Airkeys：只分享地址的冷钱包',
		description:
			'Airkeys 把一台断网的闲置 Android 手机变成冷钱包，支持比特币、以太坊和 EVM 链。电脑拿到的只有地址；账户的公钥只在它转出或签名时才交给电脑。开源。'
	},
	nav: {
		how: '原理',
		security: '安全',
		download: '下载',
		faq: '常见问题',
		source: '源码',
		app: '网页助手'
	},
	hero: {
		eyebrow: '开源 · 离线 Android 手机 · 比特币与 EVM',
		// a line may break only after the comma (h1 keeps CJK words whole)
		title: '在你转出之前，\u200b公钥不会暴露。',
		lead: '一台断网的闲置手机只在内存中保存助记词，由它派生私钥并在本机签名。电脑拿到的只有地址；账户的公钥只会随这个账户签好的交易或签名交给电脑。',
		primary: '下载 Android 版',
		secondary: '原理',
		note: released
			? '免费。适用于 Android 8 及以上的 APK，在手机断网时安装。'
			: '免费，适用于 Android 8 及以上。首个版本正在准备中。'
	},
	shots: [
		{ src: 'home.png', alt: '手机上一个账户的比特币和以太坊地址' },
		{ src: 'code.png', alt: '手机以动态码展示账户' }
	],
	facts: ['只给地址', '只在离线时签名', '不存储', 'MIT 开源'],
	why: {
		title: '大多数冷钱包会把公钥交给电脑',
		lead: '足够大的量子计算机可能从公钥算出私钥。任何钱包在账户转出时都会公开它的公钥；但按常见用法，大多数冷钱包连从未转出的账户的公钥也一并交了出去。',
		head: ['常见用法', '电脑拿到的'],
		rows: [
			['Ledger Live、Trezor Suite', '每个比特币账户的扩展公钥'],
			['硬件钱包接入 MetaMask', '扩展公钥，即所有账户的公钥'],
			['二维码隔离冷钱包', '一次导出的扩展公钥'],
			['Airkeys', '只有地址']
		]
	},
	how: {
		title: '原理',
		flow: {
			phone: '离线手机',
			phoneNote: '签名，不存储',
			code: '动态码',
			codeNote: '一边显示，一边读取',
			web: '网页助手',
			webNote: '查余额、广播'
		},
		steps: [
			{
				title: '让手机断网',
				text: '打开飞行模式，关闭 Wi-Fi 和蓝牙。Airkeys 确认手机已离线后才开始工作。'
			},
			{
				title: '输入助记词',
				text: '手动输入（可带密码短语），或扫描 SeedQR（标准或紧凑格式）。助记词只在内存里，从不保存。'
			},
			{
				title: '连接',
				text: '手机把地址显示成动态码，网页助手用摄像头读取。'
			},
			{
				title: '转出',
				text: '网页助手准备转账；手机列出每个收款方、金额和手续费，你按住按钮时签名。'
			}
		]
	},
	bunker: {
		title: '地堡模式',
		lead: '转出会暴露账户的公钥。地堡模式默认开启，在同一次签名里把剩余资产转到一个新账户。',
		points: [
			{
				title: '地堡与已暴露',
				text: '网页助手把总资产分成两部分：公钥从未暴露的，和需要转移的。'
			},
			{
				title: '也可以当普通冷钱包',
				text: '关掉地堡模式：转出时只转你填写的金额，找零留在原账户。'
			}
		],
		alt: '网页助手的总资产，分为地堡和已暴露两部分'
	},
	features: {
		title: '保护措施',
		items: [
			{
				title: '强制断网',
				text: '只要手机检测到网络、Wi-Fi、移动数据或蓝牙开着，就不显示、不扫码、不签名。'
			},
			{
				title: '不存储',
				text: '助记词只在内存里，关闭钱包即清除：没有账户、文件或备份。Android 版没有联网权限。'
			},
			{
				title: '明文签名',
				text: '对比特币和 EVM 账户，手机根据请求的字段自己构造每笔交易，签名前显示每个收款方、金额和手续费，按住才签。'
			},
			{
				title: '交易由手机组装',
				text: '比特币和 EVM 账户只签手机自己组装的交易：比特币花费，以及原生币或 ERC-20 转账。从不签调用数据、原始交易或裸哈希。另当别论、手机上也明说的：EVM 账户盲签 Safe 交易、类型化数据或消息，用 Elume 读同一个动态码来看懂；以及通行密钥模式，用独立的密钥为 SignThis 页面签名。',
				passkey: '通行密钥模式'
			},
			{
				title: '可读的动态码',
				text: '两个 App 都会显示动态码里的 JSON，你可以自己核对没有密钥离开手机。'
			},
			{
				title: '屏幕保护',
				text: '输入助记词的界面不会出现在截屏、录屏和多任务界面里，并要求键盘不学习输入内容。'
			}
		],
		tests: '每项保护措施的测试检查了什么',
		note: '尚未经过第三方审计。请先用小额，并使用恢复过出厂设置的手机。'
	},
	threats: {
		title: '谁能做什么',
		head: ['如果别人拿到', '能做到', '做不到'],
		rows: [
			[
				'你的电脑或网页助手',
				'看到你的地址和余额；向手机发起转账请求，或请求一个手机读不懂的签名（手机会注明）。',
				'签名；让收款方、金额或手续费不出现在手机的核对页上；得知从未转出或签名过的账户的公钥。'
			],
			['你的手机，钱包已关闭', '', '在 Airkeys 的数据里找到助记词或密钥：它什么都不存。'],
			[
				'你的手机，钱包开着',
				'像你一样签任何东西：没有 PIN，钱包在后台也保持打开，直到你关闭它。',
				''
			],
			[
				'能破解 secp256k1 的量子计算机',
				'算出转出或签名过的账户的私钥：从它签过的东西里就能读出公钥，链上和交易池里都有。',
				'算出从未转出或签名过的账户的私钥：外界只知道它公钥的哈希。'
			],
			['手机系统的控制权，或手机上的恶意软件', '在你输入时读到助记词。', ''],
			['你的助记词', '一切，在任何钱包里。Airkeys 不生成也不保存它，保管好它是你的事。', '']
		]
	},
	networks: {
		title: '网络',
		bitcoin:
			'P2WPKH 账户，路径 m/65738275′/84′/0′/0′/0′/i′，每一步都硬化：转出之前公钥一直是哈希（Taproot 输出会直接显示公钥）。可以付款到任何地址类型；交易可替换（RBF）。',
		evm: '账户路径 m/65738275′/44′/60′/0′/0′/i′，每一步都硬化。以 EIP-1559 或旧格式转账原生币和约 300 种已收录代币，支持',
		more: '等另外 {n} 个网络，也可以添加任何 EVM 链。'
	},
	web: {
		title: '网页助手',
		lead: '一个静态网站：查询余额、准备转账，接收要交给手机签名的 Safe 交易或消息，并广播手机签好的交易。它从不接触助记词，也无法签名。',
		points: [
			'节点由你选择；默认的公共节点能看出你的地址属于同一个钱包',
			'没有统计代码，也不需要账号，浏览器扩展也一样',
			'按地堡与已暴露汇总资产'
		],
		open: '打开网页助手',
		alt: '网页助手：余额，以及以动态码交给手机的一笔转账',
		extension: '下载浏览器扩展',
		install:
			'适用于 Chrome、Edge 和 Brave：解压后在 chrome://extensions 里“加载已解压的扩展程序”。新版本及其 SHA-256 在',
		releases: '发布页面',
		after: '。'
	},
	platforms: {
		title: '只支持 Android',
		lead: '断网的手机，更新也得在断网时完成。Android 可以在所有无线都关闭时从文件安装签名的 APK，并且只接受签名证书相同的更新。iPhone 只能联网从 App Store 获取 App，所以没有 iPhone 版。',
		android: 'Android 8 或更高版本',
		caption: '已在三星 Galaxy S22 和红米 K40 上测试。'
	},
	open: {
		title: '开源，可恢复',
		items: [
			{
				title: '没有 Airkeys 也能恢复',
				text: '用 Bitcoin Core 和 Foundry，根据助记词和两条公开的路径找回资产。',
				link: { label: '恢复指南', path: 'docs/RECOVERY.md' }
			},
			{
				title: '独立验证',
				text: '签好的交易由 Bitcoin Core（regtest）打包，并在以太坊主网的 anvil 分叉上执行。',
				link: { label: '验证了什么', path: 'docs/DESIGN.md#what-is-verified' }
			},
			{
				title: '公开的协议',
				text: '每条消息都有公开的规范；旧版本可能误读的改动，会使用新的版本号。'
			}
		],
		protocol: '协议',
		security: '安全政策',
		source: '源码'
	},
	download: {
		title: '下载',
		lead: '免费，MIT 许可证：一个用 Airkeys 发布密钥签名的 APK，不在任何应用商店上架。',
		steps: [
			'在电脑上下载 APK，并对照发布页核对它的 SHA-256。',
			'在手机上打开飞行模式，关闭 Wi-Fi 和蓝牙。',
			'用 USB 把 APK 复制到手机，在“文件”里打开安装；或者运行 adb install -r airkeys-android.apk。',
			'更新也一样：先关闭钱包，再用同样的方式覆盖安装。'
		],
		button: '下载 APK',
		checksum: 'SHA-256 和更新说明',
		certificate: '签名证书 SHA-256',
		soon: '首个版本正在准备中。',
		build: { label: '或者从源码编译', guide: 'README.md#build' }
	},
	faq: {
		title: '常见问题',
		items: [
			{
				q: '手机到底签什么？',
				a: '它自己组装的交易：从自己账户发出的比特币花费，以及 EVM 链上的原生币或 ERC-20 转账。其他交易一律拒绝：授权、合约调用、原始交易。另当别论的是：EVM 账户可以签类型化数据或消息，比如以 owner 身份批准一笔 Safe 交易，这是盲签，手机会明说，并给出 8 位数字，与读同一个动态码的 Elume 核对。在通行密钥模式下，它是 SignThis 页面的安全密钥：用不属于任何账户的密钥签名它读不懂的哈希，所签内容由那个页面显示。',
				passkey: '通行密钥模式'
			},
			{
				q: 'Airkeys 账户能当 Safe 的 owner 吗？',
				a: '能，作为多签的一个 owner。手机盲签 Safe 交易：它显示 Safe、收款方、金额和是否为委托调用，以及 8 位数字，Elume 读同一个动态码时显示的数字相同。这个账户里别放资产：签名和转账一样会公开它的公钥。'
			},
			{
				q: '谁能看到我的地址？',
				a: '网页助手，以及它查询的节点，它们能看出这些地址属于同一个钱包。把节点换成你自己的，就只有你知道。'
			},
			{
				q: 'Airkeys 会生成助记词吗？',
				a: '不会。请使用 12 到 24 个词的标准 BIP-39 助记词，可以带密码短语。'
			},
			{
				q: '其他钱包能看到同样的地址吗？',
				a: '不能：路径是 Airkeys 自己的。接受完整硬化路径的工具能找到它们，比如 Bitcoin Core 的 descriptor 或 Foundry 的 cast。'
			},
			{
				q: '量子计算机真的是威胁吗？',
				a: '目前还不是：现在没有量子计算机能破解比特币和以太坊使用的密钥，什么时候能也没人知道。如果资产要放很多年，把公钥藏起来是低成本的预防：只分享地址不花钱，地堡模式只多付转移的手续费。'
			},
			{
				q: '怎么确认我的 App 是正版？',
				a: '核对 APK 的签名证书：apksigner verify --print-certs 会打印它的 SHA-256，应与“下载”部分和 README 里的一致。之后 Android 会拒绝任何用其他密钥签名的更新，所以只有第一次安装需要核对。'
			}
		]
	},
	cta: {
		title: 'Airkeys Android 版',
		text: released
			? '免费。一个 APK，安装和更新都在手机断网时完成。'
			: '免费。首个版本正在准备中。',
		download: '下载 APK',
		app: '打开网页助手'
	},
	footer: {
		license: '以 MIT 许可证开源。',
		security: '报告安全漏洞',
		protocol: '协议',
		passkey: '通行密钥',
		warning: '尚未经过第三方审计。',
		terms: '服务条款',
		privacy: '隐私政策'
	}
};
