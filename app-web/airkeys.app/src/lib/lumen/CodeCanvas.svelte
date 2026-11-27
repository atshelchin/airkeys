<script lang="ts">
	// Plays a message as Lumen Code at a speed (plan.ts): an animated grid the phone's camera
	// reads, filling the area it is given, in that area's shape, at the reference sender's low
	// density whatever the message's size; the speed sets the frame rate only. Cells are a whole
	// number of device pixels, never smoothed: each frame is a canvas of one pixel per cell that
	// the GPU scales up, under the code's fixed parts.
	import { Renderer } from 'lumen-code/src/core/render.js';
	import { Sender, preparePayload, type PreparedPayload } from 'lumen-code/src/core/transfer.js';
	import { onDestroy } from 'svelte';
	import { t } from '#lib/i18n/index.svelte.ts';
	import {
		ECC,
		MODE,
		QUIET,
		fps,
		measureRefresh,
		full,
		mmPerCssPx,
		type Geometry,
		type Speed
	} from './plan.ts';

	let { data, name, speed }: { data: Uint8Array; name: string; speed: Speed } = $props();
	let canvas: HTMLCanvasElement;
	let width = $state(0);
	let height = $state(0);
	let refresh = $state(60);
	const rate = $derived(fps(speed, refresh));
	let runs = 0; // calls of start(): an older one, still waiting, gives way
	let plays = 0; // loops started: only the newest draws
	let raf = 0;
	let sleep: ReturnType<typeof setTimeout> | undefined;
	// the message, prepared once; the sender, kept while the grid stays the same
	let prepared: { data: Uint8Array; name: string; p: Promise<PreparedPayload> } | undefined;
	let shown: { tx: Sender; speed: Speed; data: Uint8Array; g: Geometry } | undefined;

	$effect(() => {
		measureRefresh().then((hz) => (refresh = hz));
	});

	async function start(bytes: Uint8Array, file: string, at: Speed, w: number, h: number) {
		const run = ++runs;
		if (w < 50 || h < 50) return;
		if (prepared?.data !== bytes || prepared.name !== file)
			prepared = { data: bytes, name: file, p: preparePayload(bytes, file) };
		const payload = await prepared.p;
		const dpr = window.devicePixelRatio || 1;
		const coarse = matchMedia('(pointer: coarse)').matches;
		const mm = mmPerCssPx(coarse, Math.min(screen.width, screen.height));
		const g = full(w, h, dpr, mm);
		if (run !== runs) return;
		// the same grid: the same transfer, the phone keeps what it has read (another speed
		// changes only the rate, which the frames follow as they play)
		const same = shown && shown.data === bytes;
		const keep = same && shown!.g.X === g.X && shown!.g.Y === g.Y;
		if (keep && shown!.g.s === g.s) return;
		stop();
		const tid = crypto.getRandomValues(new Uint16Array(1))[0];
		const tx = keep
			? shown!.tx
			: new Sender(payload, { mode: MODE, ecc: ECC, X: g.X, Y: g.Y, tid });
		shown = { tx, speed: at, data: bytes, g };
		play(tx, g, dpr);
	}

	function play(tx: Sender, g: Geometry, dpr: number) {
		const mine = ++plays;
		const r = new Renderer(tx.layout, MODE, g.s, QUIET);
		canvas.width = r.width;
		canvas.height = r.height;
		canvas.style.width = `${r.width / dpr}px`;
		canvas.style.height = `${r.height / dpr}px`;
		canvas.dataset.grid = `${g.X}x${g.Y}`;
		canvas.dataset.bytes = String(tx.bytesPerFrame());
		const ctx = canvas.getContext('2d', { alpha: false })!;
		ctx.imageSmoothingEnabled = false;
		// the code's fixed parts at full size, transparent where the cells show through
		const mask = document.createElement('canvas');
		mask.width = r.width;
		mask.height = r.height;
		const mctx = mask.getContext('2d')!;
		const mimg = mctx.createImageData(r.width, r.height);
		new Uint32Array(mimg.data.buffer).set(r.maskLayer());
		mctx.putImageData(mimg, 0, 0);
		// one pixel per cell, quiet zone included
		const cells = document.createElement('canvas');
		cells.width = g.X + 2 * QUIET;
		cells.height = g.Y + 2 * QUIET;
		const cctx = cells.getContext('2d', { alpha: false })!;
		const cimg = cctx.createImageData(cells.width, cells.height);
		const cpx = new Uint32Array(cimg.data.buffer).fill(r.ink);
		const build = () => {
			r.cellPixels(tx.nextFrame().cells, cpx);
			cctx.putImageData(cimg, 0, 0);
		};
		const flip = () => {
			ctx.drawImage(cells, 0, 0, r.width, r.height);
			ctx.drawImage(mask, 0, 0);
		};
		build();
		flip();
		build();
		// flip on the refresh nearest a fixed schedule, so every rate keeps its cadence; slow
		// rates sleep until shortly before a flip, fast ones look at every refresh
		let due = 0;
		const tick = (ts: number) => {
			if (mine !== plays) return;
			const period = 1000 / rate;
			if (!due || ts - due > 2 * period) due = ts; // the start, or after a stall
			if (ts + 500 / refresh >= due) {
				const t0 = performance.now();
				flip();
				build(); // the next frame, ready for its refresh
				due = Math.max(due + period, ts + period / 2);
				if (import.meta.env.DEV) dev(ts, performance.now() - t0);
			}
			const wait = due - performance.now() - 20;
			if (period > 40 && wait > 0)
				sleep = setTimeout(() => (raf = requestAnimationFrame(tick)), wait);
			else raf = requestAnimationFrame(tick);
		};
		raf = requestAnimationFrame(tick);
	}

	/** Development builds: frames shown and the time each took, for measuring in a browser. */
	function dev(ts: number, ms: number) {
		const w = window as unknown as { airkeysCode?: { flips: number[]; ms: number[] } };
		const s = (w.airkeysCode ??= { flips: [], ms: [] });
		s.flips.push(ts);
		s.ms.push(ms);
		if (s.flips.length > 600) (s.flips.shift(), s.ms.shift());
	}

	function stop() {
		plays++;
		cancelAnimationFrame(raf);
		clearTimeout(sleep);
	}

	// planned again when the area settles on a new size (a window resized, a phone turned)
	let settle: ReturnType<typeof setTimeout> | undefined;
	$effect(() => {
		const args = [data, name, speed, width, height] as const;
		clearTimeout(settle);
		settle = setTimeout(() => start(...args), shown ? 200 : 0);
	});
	onDestroy(() => {
		runs++;
		stop();
		clearTimeout(settle);
	});
</script>

<div class="code" bind:clientWidth={width} bind:clientHeight={height}>
	<canvas bind:this={canvas} aria-label={t.ui.codeLabel}></canvas>
</div>

<style>
	/* the whole area it is given, dark around the code: its own quiet zone, Lumen's ink */
	.code {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
		overflow: hidden;
		background: #0a0d14;
	}
	canvas {
		image-rendering: pixelated;
		display: block;
	}
</style>
