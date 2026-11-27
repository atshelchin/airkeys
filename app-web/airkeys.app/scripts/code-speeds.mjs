// A code keeps playing when its speed changes, at the new speed's rate, as the same transfer.
// Plays the development test page (/dev/codes/, CodeCanvas as the Send screen shows it) in
// headless Chrome, switches speed eight times and counts the frames shown (CodeCanvas records
// each flip in development builds). A change of speed once stopped the code on one frame.
//
//   node scripts/code-speeds.mjs        (needs Chrome; starts the development server itself)
import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const CHROME = process.env.CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const PORT = Number(process.env.PORT ?? 5199);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const children = [];
const quit = (code) => {
	for (const c of children) c.kill();
	process.exit(code);
};

const vite = spawn(
	'npx',
	['vite', 'dev', '--port', String(PORT), '--strictPort', '--host', '127.0.0.1'],
	{
		cwd: path.join(HERE, '..'),
		stdio: 'ignore'
	}
);
children.push(vite);
const url = `http://127.0.0.1:${PORT}/dev/codes/?speed=fast&size=large`;
for (let i = 0; ; i++) {
	if (i > 300) (console.log('FAIL  the development server did not start'), quit(1));
	try {
		if ((await fetch(url)).ok) break;
	} catch {
		/* not up yet */
	}
	await sleep(200);
}

const profile = mkdtempSync(path.join(tmpdir(), 'airkeys-speeds-'));
const chrome = spawn(
	CHROME,
	[
		'--headless=new',
		'--remote-debugging-port=0',
		`--user-data-dir=${profile}`,
		'--no-first-run',
		'--window-size=1440,800',
		'about:blank'
	],
	{ stdio: 'ignore' }
);
children.push(chrome);
let page;
for (let i = 0; !page && i < 600; i++) {
	await sleep(100);
	try {
		const port = Number(
			readFileSync(path.join(profile, 'DevToolsActivePort'), 'utf8').split('\n')[0]
		);
		page = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(
			(p) => p.type === 'page'
		);
	} catch {
		/* not up yet */
	}
}
if (!page) (console.log('FAIL  Chrome did not start'), quit(1));
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0;
const waiting = new Map();
ws.onmessage = (m) => {
	const msg = JSON.parse(m.data);
	if (msg.id && waiting.has(msg.id)) (waiting.get(msg.id)(msg.result), waiting.delete(msg.id));
};
const send = (method, params = {}) =>
	new Promise((r) => (waiting.set(++id, r), ws.send(JSON.stringify({ id, method, params }))));
const js = async (expr) =>
	(await send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true }))
		.result?.value;

await send('Page.navigate', { url });
for (let i = 0; !(await js('!!window.airkeysCode && window.airkeysCode.flips.length > 10')); i++) {
	if (i > 200) (console.log('FAIL  the code never played'), quit(1));
	await sleep(100);
}
// frames shown in the last `ms`, as frames a second, and the screen's rate as the page measured it
const rate = (ms) =>
	js(
		`new Promise((r) => { const n = window.airkeysCode.flips.length; setTimeout(() => r((window.airkeysCode.flips.length - n) * 1000 / ${ms}), ${ms}); })`
	);
const lead = () => js("document.querySelector('.lead').textContent.replace(/\\s+/g, ' ')");
const grid = () => js("document.querySelector('.area canvas').dataset.grid");

const MAX = { slow: 12, fast: 20, ultra: 30 };
const KEY = { slow: '1', fast: '2', ultra: '3' };
let failed = 0;
const first = await grid();
for (const speed of ['ultra', 'slow', 'fast', 'ultra', 'fast', 'slow', 'ultra', 'fast']) {
	await js(`dispatchEvent(new KeyboardEvent('keydown', { key: '${KEY[speed]}' }))`);
	await sleep(700); // the area settles (200 ms) and the rate takes over
	const got = await rate(2000);
	const hz = Number((await lead()).match(/\((\d+) Hz\)/)?.[1] ?? 60);
	const want = hz / Math.max(1, Math.ceil(hz / MAX[speed] - 0.01));
	const ok = got > 0.8 * want && got < 1.2 * want && (await grid()) === first;
	if (!ok) failed++;
	console.log(
		`${ok ? 'ok  ' : 'FAIL'}  ${speed}: ${got.toFixed(1)} frames a second, want ${want.toFixed(1)}; grid ${await grid()}`
	);
}
console.log(
	failed ? `FAIL  ${failed} of 8` : 'ok    every change of speed kept the code playing at its rate'
);
quit(failed ? 1 : 0);
