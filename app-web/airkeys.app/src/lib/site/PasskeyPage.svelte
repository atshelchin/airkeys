<script lang="ts">
	// The passkey page of airkeys.app, in either language: the words are passkey.ts's.
	import { type PasskeyContent, example, developerLinks, mark } from './passkey';
	import { site, repoFile, securityReport } from './site';
	import Mark from '#lib/ui/Mark.svelte';

	let { c }: { c: PasskeyContent } = $props();
	// relative links: the page works from any folder it is hosted in
	const home = '../';
	const app = $derived(c.lang === 'en' ? '../app/' : '../../app/');
	const other = $derived(c.lang === 'en' ? '../zh/passkey/' : '../../passkey/');
	// the line both screens show: the drawing signs with the passkey of the first nickname below
	const line = { site: example.site, mark: mark(example.nickname), digits: example.digits };

	// A drawing of a Lumen code, not a readable one: four corner marks, then cells of the code's
	// colours from a fixed seed, so the page looks the same on every visit.
	const CELLS = 33;
	const COLOURS = ['#ffffff', '#ffd21f', '#00c3f5', '#ff2e93'];
	function drawing(): string[] {
		let seed = 0x2bd806c9;
		const random = () => {
			seed = (seed + 0x6d2b79f5) | 0;
			let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
			t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
			return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
		};
		const paths = COLOURS.map(() => '');
		const cell = (x: number, y: number, colour: number) => {
			if (colour >= 0) paths[colour] += `M${x} ${y}h1v1h-1z`;
		};
		// a finder: white ring, black ring, white centre; `size` 7 or 5, one black cell around it
		const finders = [
			[0, 0, 7],
			[CELLS - 7, 0, 7],
			[0, CELLS - 7, 7],
			[CELLS - 6, CELLS - 6, 5]
		];
		const finder = (x: number, y: number) => {
			for (const [fx, fy, size] of finders) {
				if (x >= fx - 1 && x <= fx + size && y >= fy - 1 && y <= fy + size) {
					const d = Math.min(x - fx, y - fy, fx + size - 1 - x, fy + size - 1 - y);
					if (d < 0) return -1;
					return d === 0 || d >= 2 ? 0 : -1;
				}
			}
			return undefined;
		};
		for (let y = 0; y < CELLS; y++) {
			for (let x = 0; x < CELLS; x++) {
				const f = finder(x, y);
				if (f !== undefined) cell(x, y, f);
				else {
					const r = random();
					cell(x, y, r < 0.22 ? -1 : r < 0.3 ? 0 : 1 + Math.floor(((r - 0.3) / 0.7) * 3));
				}
			}
		}
		return paths;
	}
	const code = drawing();
	const url = $derived(`${site.url}/${c.lang === 'en' ? '' : 'zh/'}passkey/`);
</script>

<svelte:head>
	<title>{c.meta.title}</title>
	<meta name="description" content={c.meta.description} />
	<link rel="canonical" href={url} />
	<link rel="alternate" hreflang="en" href="{site.url}/passkey/" />
	<link rel="alternate" hreflang="zh-Hans" href="{site.url}/zh/passkey/" />
	<link rel="alternate" hreflang="x-default" href="{site.url}/passkey/" />
	<meta property="og:type" content="website" />
	<meta property="og:site_name" content="Airkeys" />
	<meta property="og:title" content={c.meta.title} />
	<meta property="og:description" content={c.meta.description} />
	<meta property="og:url" content={url} />
	<meta property="og:image" content="{site.url}/screens/card.png" />
	<meta name="twitter:card" content="summary_large_image" />
</svelte:head>

<a class="skip" href="#main">{c.lang === 'zh' ? '跳到正文' : 'Skip to content'}</a>

<header class="bar">
	<nav class="wrap nav" aria-label="Airkeys">
		<a class="brand" href={home}><Mark size={30} /><span>{c.nav.home}</span></a>
		<div class="links">
			<a class="pill" href={other} hreflang={c.lang === 'en' ? 'zh-Hans' : 'en'}>{c.nav.other}</a>
			<a class="button tonal small-button" href={app}>{c.nav.app}</a>
		</div>
	</nav>
</header>

<main id="main">
	<section class="hero wrap">
		<p class="eyebrow">{c.hero.eyebrow}</p>
		<h1>{c.hero.title}</h1>
		<p class="lead">{c.hero.lead}</p>
	</section>

	<section class="wrap" aria-label={c.scene.label}>
		<div class="scene">
			<figure class="window" aria-label={c.scene.page}>
				<figcaption><span class="dots" aria-hidden="true"></span>{c.scene.page}</figcaption>
				<div class="page">
					<div class="code">
						<span class="n">1</span>
						<svg
							viewBox="-2 -2 {CELLS + 4} {CELLS + 4}"
							aria-hidden="true"
							shape-rendering="crispEdges"
						>
							<rect x="-2" y="-2" width={CELLS + 4} height={CELLS + 4} fill="#000" />
							{#each code as d, i (i)}<path {d} fill={COLOURS[i]} />{/each}
						</svg>
					</div>
					<p class="line">
						<span class="n">3</span>{line.site} · <b>{line.mark}</b> · {line.digits}
					</p>
				</div>
			</figure>

			<div class="wire" aria-hidden="true">
				<span class="to"><span class="n">2</span></span>
				<span class="back"><span class="n">5</span></span>
			</div>

			<figure class="phone" aria-label="Airkeys">
				<div class="screen">
					<p class="top"><span aria-hidden="true">‹</span>{c.scene.phone.title}</p>
					<p class="site">{line.site}</p>
					<p class="statement">{c.scene.phone.statement}</p>
					<div class="compare">
						<p class="line">
							<span class="n">3</span>{line.site} · <b>{line.mark}</b> · {line.digits}
						</p>
						<p class="hint">{c.scene.phone.compareHint}</p>
					</div>
					<div class="hold">
						<span class="lamp-button"><span class="n">4</span>{c.scene.phone.hold}</span>
						<span class="quiet-button">{c.scene.phone.reject}</span>
					</div>
				</div>
			</figure>
		</div>

		<ol class="steps">
			{#each c.scene.steps as step, i (step)}
				<li><span class="n">{i + 1}</span>{step}</li>
			{/each}
		</ol>
	</section>

	<section class="section wrap nickname">
		<h2>{c.nickname.title}</h2>
		<p
			class="formula"
			aria-label="{c.nickname.phrase} + {c.nickname.nickname} → {c.nickname.passkey}"
		>
			<span class="chip">{c.nickname.phrase}</span>
			<span class="op" aria-hidden="true">+</span>
			<span class="chip">{c.nickname.nickname}</span>
			<span class="op" aria-hidden="true">→</span>
			<span class="chip lamp">{c.nickname.passkey}</span>
		</p>
		<p class="section-lead">{c.nickname.stored}</p>
		<div class="card marks">
			{#each c.nickname.rows as row (row.nickname)}
				<div class="mark-row">
					<code class="typed">{row.nickname}</code>
					<span class="arrow" aria-hidden="true">→</span>
					<code class="mark">{mark(row.nickname)}</code>
					<span class="note">{row.note}</span>
				</div>
			{/each}
		</div>
		<p class="caption">{c.nickname.mark}<br />{c.nickname.rule}</p>
	</section>

	<section class="section wrap">
		<h2>{c.cautions.title}</h2>
		<div class="card table-card cautions">
			<table>
				<thead>
					<tr>
						{#each c.cautions.head as h (h)}<th scope="col">{h}</th>{/each}
					</tr>
				</thead>
				<tbody>
					{#each c.cautions.rows as [who, can, cannot] (who)}
						<tr>
							<th scope="row">{who}</th>
							<td data-head={c.cautions.head[1]}>{can}</td>
							<td data-head={c.cautions.head[2]}>{cannot}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
		<p class="caveat">{c.cautions.advice}</p>
	</section>

	<section class="section wrap developers">
		<p>{c.developers.text}</p>
		<a class="more" href={repoFile(developerLinks.protocol)} rel="external"
			>{c.developers.protocol} →</a
		>
		<a class="more" href={repoFile(developerLinks.vectors)} rel="external"
			>{c.developers.vectors} →</a
		>
	</section>

	<p class="wrap get">
		<a class="button primary" href="{home}#download">{c.hero.button}</a>
		<span class="note">{c.hero.note}</span>
	</p>
</main>

<footer class="footer">
	<div class="wrap footer-inner">
		<div class="brand"><Mark size={24} /><span>Airkeys</span></div>
		<p>{c.footer.license}</p>
		<p>
			<a href={repoFile('docs/PROTOCOL.md')} rel="external">{c.footer.protocol}</a>
			·
			<a href={securityReport} rel="external"
				>{c.lang === 'zh' ? '报告安全漏洞' : 'Report a vulnerability'}</a
			>
			· <a href="../terms/">{c.footer.terms}</a>
			· <a href="../privacy/">{c.footer.privacy}</a>
			· <a href={site.repository} rel="external">GitHub</a>
			· <a href={other} hreflang={c.lang === 'en' ? 'zh-Hans' : 'en'}>{c.nav.other}</a>
		</p>
		<p class="quiet">
			© 2026 <a href={site.operator.url} rel="external">{site.operator.name}</a> ·
			<a href="mailto:{site.email}" rel="external">{site.email}</a>
		</p>
	</div>
</footer>

<style>
	.wrap {
		width: min(1120px, 100% - 2 * var(--gutter));
		margin-inline: auto;
	}
	:global(body) {
		--gutter: 20px;
		overflow-x: hidden;
	}
	.skip {
		position: absolute;
		left: -999px;
		top: 8px;
		background: var(--surface);
		padding: 8px 12px;
		border-radius: 8px;
		z-index: 10;
	}
	.skip:focus {
		left: 8px;
	}

	/* Header, as on the landing page */
	.bar {
		position: sticky;
		top: 0;
		z-index: 5;
		background: color-mix(in srgb, var(--bg) 82%, transparent);
		backdrop-filter: saturate(1.4) blur(12px);
		-webkit-backdrop-filter: saturate(1.4) blur(12px);
		border-bottom: 1px solid color-mix(in srgb, var(--stroke) 70%, transparent);
	}
	.nav {
		display: flex;
		align-items: center;
		justify-content: space-between;
		height: 64px;
		gap: 16px;
	}
	.brand {
		display: inline-flex;
		align-items: center;
		gap: 10px;
		color: var(--text);
		font-weight: 650;
		font-size: 19px;
	}
	.brand:hover {
		text-decoration: none;
	}
	.links {
		display: flex;
		align-items: center;
		gap: 22px;
		font-size: 15px;
	}
	.links a.pill {
		color: var(--text);
		border: 1px solid var(--stroke);
		background: var(--surface);
		border-radius: 999px;
		padding: 4px 14px;
	}
	.button {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		min-height: 50px;
		padding: 0 24px;
		border-radius: 14px;
		font-weight: 600;
		font-size: 16px;
		border: none;
		transition:
			transform 0.15s ease,
			filter 0.15s ease;
	}
	.button:hover {
		transform: translateY(-1px);
		filter: brightness(1.05);
		text-decoration: none;
	}
	.primary {
		background: var(--lamp);
		color: var(--on-lamp);
		box-shadow: 0 8px 28px rgb(242 181 68 / 22%);
	}
	.tonal {
		background: color-mix(in srgb, var(--lamp) 12%, var(--surface));
		color: var(--lamp);
	}
	.small-button {
		min-height: 38px;
		padding: 0 16px;
		font-size: 14px;
		border-radius: 11px;
		box-shadow: none;
	}
	@media (max-width: 420px) {
		.small-button {
			display: none;
		}
	}

	/* Hero */
	.hero {
		padding-block: 72px 36px;
	}
	.eyebrow {
		color: var(--lamp);
		font-weight: 600;
		font-size: 14px;
		letter-spacing: 0.02em;
		margin-bottom: 16px;
	}
	h1 {
		max-width: 13em;
		text-wrap: balance;
		word-break: keep-all;
		font-size: clamp(38px, 5.6vw, 62px);
		font-weight: 700;
		line-height: 1.08;
		letter-spacing: -0.03em;
	}
	.lead {
		font-size: clamp(17px, 1.6vw, 20px);
		color: var(--dim);
		margin-top: 20px;
		max-width: 36em;
		line-height: 1.6;
	}
	.note {
		font-size: 14px;
		color: var(--faint);
	}

	/* The step numbers, on the drawing and under it */
	.n {
		display: inline-grid;
		place-items: center;
		flex: none;
		width: 24px;
		height: 24px;
		border-radius: 50%;
		background: var(--lamp);
		color: var(--on-lamp);
		font: 700 13px/1 var(--sans);
		letter-spacing: 0;
	}

	/* One signing: the page, the wire, the phone */
	.scene {
		position: relative;
		display: grid;
		grid-template-columns: minmax(0, 1.2fr) 96px minmax(0, 0.8fr);
		align-items: center;
		padding: 40px;
		border-radius: 24px;
		border: 1px solid var(--stroke);
		background:
			radial-gradient(circle at 70% 30%, rgb(242 181 68 / 12%), transparent 55%), var(--surface);
	}
	figure {
		margin: 0;
	}
	.window {
		border-radius: var(--radius);
		border: 1px solid var(--stroke);
		background: var(--bg);
		box-shadow: 0 18px 48px rgb(0 0 0 / 45%);
		overflow: hidden;
	}
	.window figcaption {
		display: flex;
		align-items: center;
		gap: 14px;
		padding: 10px 16px;
		font-size: 13px;
		color: var(--faint);
		background: var(--raised);
		border-bottom: 1px solid var(--stroke);
	}
	.dots {
		width: 44px;
		height: 10px;
		background: radial-gradient(circle at 5px 5px, var(--stroke) 4px, transparent 4.5px) 0 0 / 17px
			10px repeat-x;
	}
	.page {
		display: grid;
		justify-items: center;
		gap: 22px;
		padding: 32px 24px 28px;
	}
	.code {
		position: relative;
		width: min(100%, 260px);
	}
	.code svg {
		display: block;
		width: 100%;
		height: auto;
		border-radius: 6px;
	}
	.code > .n {
		position: absolute;
		top: -10px;
		left: -10px;
	}
	.line {
		position: relative;
		display: inline-block;
		padding: 8px 14px;
		border-radius: 10px;
		font: 500 17px/1.3 var(--mono);
		white-space: nowrap;
		color: var(--text);
		background: color-mix(in srgb, var(--lamp) 9%, transparent);
		box-shadow: 0 0 0 1px color-mix(in srgb, var(--lamp) 55%, transparent);
	}
	.line b {
		color: var(--lamp);
		font-weight: 600;
	}
	.line > .n {
		position: absolute;
		left: -12px;
		top: -12px;
	}

	/* two-way: the request goes to the phone, the reply comes back */
	.wire {
		display: grid;
		gap: 36px;
		justify-items: center;
	}
	.wire > span {
		position: relative;
		display: grid;
		place-items: center;
		width: 72px;
		height: 2px;
		background: var(--lamp);
	}
	.wire > span::after {
		content: '';
		position: absolute;
		top: -5px;
		border: 6px solid transparent;
	}
	.wire .to::after {
		right: -2px;
		border-left: 9px solid var(--lamp);
		border-right: 0;
	}
	.wire .back {
		background: var(--dim);
	}
	.wire .back::after {
		left: -2px;
		border-right: 9px solid var(--dim);
		border-left: 0;
	}
	.wire .n {
		position: relative;
		top: -18px;
	}
	.wire .back .n {
		background: color-mix(in srgb, var(--lamp) 14%, var(--surface));
		color: var(--lamp);
		top: 18px;
	}

	.phone {
		justify-self: center;
		width: min(100%, 320px);
		padding: 10px;
		border-radius: 34px;
		border: 1px solid var(--stroke);
		background: #000;
		box-shadow:
			0 1px 2px rgb(0 0 0 / 30%),
			0 18px 48px rgb(0 0 0 / 45%);
	}
	.screen {
		display: grid;
		gap: 12px;
		padding: 18px 14px 14px;
		border-radius: 25px;
		background: var(--bg);
		font-size: 12px;
	}
	.screen > * {
		min-width: 0;
	}
	.top {
		display: flex;
		gap: 12px;
		font-weight: 600;
		font-size: 14px;
	}
	.top span {
		color: var(--dim);
	}
	.site {
		font-size: 19px;
		font-weight: 650;
		letter-spacing: -0.01em;
	}
	.statement {
		padding: 9px 11px;
		border-radius: 10px;
		color: var(--dim);
		line-height: 1.45;
		background: color-mix(in srgb, var(--warn) 9%, transparent);
		border: 1px solid color-mix(in srgb, var(--warn) 30%, transparent);
	}
	.compare {
		display: grid;
		gap: 8px;
		padding: 12px 10px;
		border-radius: 12px;
		background: var(--surface);
		border: 1px solid var(--stroke);
	}
	.compare .line {
		justify-self: start;
		font-size: 12px;
		padding: 6px 8px;
	}
	.hint {
		color: var(--faint);
		line-height: 1.45;
	}
	.hold {
		display: grid;
		gap: 8px;
		margin-top: 4px;
	}
	.lamp-button,
	.quiet-button {
		position: relative;
		display: grid;
		place-items: center;
		min-height: 40px;
		border-radius: 12px;
		font-weight: 600;
		font-size: 13px;
	}
	.lamp-button {
		background: var(--lamp);
		color: var(--on-lamp);
	}
	.lamp-button .n {
		position: absolute;
		top: -10px;
		right: -8px;
		background: var(--text);
		color: var(--bg);
	}
	.quiet-button {
		background: var(--surface);
		border: 1px solid var(--stroke);
	}

	.steps {
		list-style: none;
		padding: 0;
		margin: 24px 0 0;
		display: grid;
		grid-template-columns: repeat(5, 1fr);
		gap: 16px;
		font-size: 15px;
		color: var(--dim);
	}
	.steps li {
		display: flex;
		align-items: flex-start;
		gap: 10px;
		line-height: 1.45;
	}

	@media (max-width: 960px) {
		.scene {
			grid-template-columns: 1fr;
			justify-items: center;
			gap: 8px;
			padding: 28px 20px;
		}
		.scene > * {
			min-width: 0;
			max-width: 100%;
		}
		.window {
			width: 100%;
			max-width: 440px;
		}
		.wire {
			grid-auto-flow: column;
			gap: 56px;
			height: 88px;
			align-items: center;
		}
		.wire > span {
			width: 2px;
			height: 64px;
		}
		.wire .to::after {
			top: auto;
			bottom: -2px;
			right: -5px;
			border: 6px solid transparent;
			border-top: 9px solid var(--lamp);
			border-bottom: 0;
		}
		.wire .back::after {
			top: -2px;
			left: -5px;
			border: 6px solid transparent;
			border-bottom: 9px solid var(--dim);
			border-top: 0;
		}
		.wire .n,
		.wire .back .n {
			top: 0;
			left: -18px;
		}
		.wire .back .n {
			left: 18px;
		}
		.steps {
			grid-template-columns: 1fr;
			gap: 10px;
			max-width: 440px;
			margin-inline: auto;
		}
	}

	/* Sections */
	.section {
		padding-block: 96px 0;
	}
	h2 {
		text-wrap: balance;
		font-size: clamp(28px, 3.6vw, 40px);
		font-weight: 700;
		line-height: 1.15;
	}
	.section-lead {
		margin-top: 20px;
		color: var(--dim);
		max-width: 44em;
		font-size: 18px;
		line-height: 1.6;
	}
	.card {
		background: var(--surface);
		border: 1px solid var(--stroke);
		border-radius: var(--radius);
		padding: 0;
	}
	.caption {
		margin-top: 16px;
		color: var(--faint);
		font-size: 15px;
		line-height: 1.6;
	}

	/* The nickname */
	.formula {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px;
		margin-top: 32px;
	}
	.chip {
		background: var(--surface);
		border: 1px solid var(--stroke);
		border-radius: 14px;
		padding: 12px 18px;
		font-weight: 600;
	}
	.chip.lamp {
		background: var(--lamp);
		border-color: var(--lamp);
		color: var(--on-lamp);
	}
	.op {
		color: var(--faint);
		font-size: 22px;
	}
	.marks {
		margin-top: 28px;
		max-width: 760px;
	}
	.mark-row {
		display: grid;
		grid-template-columns: 7ch auto 10ch 1fr;
		align-items: center;
		gap: 14px;
		padding: 16px 20px;
		border-bottom: 1px solid var(--stroke);
	}
	.mark-row:last-child {
		border-bottom: none;
	}
	.typed {
		font: 600 17px var(--mono);
		color: var(--text);
	}
	.arrow {
		color: var(--faint);
	}
	.mark {
		justify-self: start;
		font: 600 15px var(--mono);
		color: var(--lamp);
		padding: 3px 8px;
		border-radius: 8px;
		background: color-mix(in srgb, var(--lamp) 12%, transparent);
	}
	.mark-row:last-child .mark {
		color: var(--warn);
		background: color-mix(in srgb, var(--warn) 10%, transparent);
	}
	.note {
		color: var(--dim);
	}
	.mark-row .note {
		font-size: 15px;
	}
	@media (max-width: 560px) {
		.page {
			padding: 24px 16px 20px;
		}
		.page .line {
			font-size: 13px;
			padding: 6px 10px;
		}
		.formula {
			gap: 8px;
		}
		.chip {
			padding: 9px 12px;
			font-size: 15px;
		}
		.op {
			font-size: 18px;
		}
		.mark-row {
			grid-template-columns: auto auto 1fr;
			row-gap: 6px;
			padding: 14px 16px;
		}
		.mark-row .note {
			grid-column: 1 / -1;
		}
	}

	/* Who can do what */
	.table-card {
		margin-top: 32px;
		overflow-x: auto;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: 16px;
	}
	th,
	td {
		text-align: left;
		padding: 16px 20px;
		border-bottom: 1px solid var(--stroke);
		vertical-align: top;
	}
	thead th {
		font-size: 13px;
		font-weight: 600;
		color: var(--faint);
		background: var(--raised);
	}
	tbody th {
		font-weight: 600;
		width: 28%;
	}
	td {
		color: var(--dim);
		width: 36%;
	}
	tbody tr:last-child th,
	tbody tr:last-child td {
		border-bottom: none;
	}
	@media (max-width: 640px) {
		.cautions thead {
			display: none;
		}
		.cautions tr,
		.cautions th[scope='row'],
		.cautions td {
			display: block;
			width: auto;
			font-size: 15px;
		}
		.cautions tbody th[scope='row'] {
			border-bottom: none;
			padding: 14px 14px 4px;
		}
		.cautions td {
			border-bottom: none;
			padding: 4px 14px;
		}
		.cautions td::before {
			content: attr(data-head) ': ';
			font-weight: 600;
			color: var(--faint);
		}
		.cautions td:lang(zh)::before {
			content: attr(data-head) '：';
		}
		.cautions tr {
			padding-bottom: 10px;
			border-bottom: 1px solid var(--stroke);
		}
		.cautions tbody tr:last-child {
			border-bottom: none;
		}
	}
	.caveat {
		margin-top: 24px;
		padding: 14px 18px;
		border-left: 3px solid var(--warn);
		border-radius: 4px;
		background: color-mix(in srgb, var(--warn) 7%, transparent);
		color: var(--dim);
		max-width: 44em;
		font-size: 16px;
		line-height: 1.6;
	}

	/* For developers, and the way to the app */
	.developers {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: 8px 24px;
		color: var(--dim);
	}
	.more {
		font-weight: 600;
		font-size: 15px;
	}
	.get {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px 20px;
		margin-top: 72px;
	}

	/* Footer, as on the landing page */
	.footer {
		margin-top: 96px;
		border-top: 1px solid var(--stroke);
		padding-block: 40px;
	}
	.footer-inner {
		display: grid;
		gap: 10px;
		color: var(--dim);
		font-size: 14px;
	}
	.quiet {
		color: var(--faint);
	}
	@media (max-width: 640px) {
		:global(body) {
			--gutter: 16px;
		}
		.hero {
			padding-block: 40px 24px;
		}
		.section {
			padding-block: 72px 0;
		}
	}
</style>
