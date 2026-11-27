<script lang="ts">
	// Test codes for a phone's camera, laid out as the Send screen shows a request (a line above,
	// the code in the rest of the window, a row of controls below), so the grid is the one a real
	// request gets in this window: the same at every speed, which sets the frame rate only. No wallet needed: a request-sized message, or 200 kB of
	// random bytes (as large on the wire). Keys: 1 2 3 the speeds, s / l the message.
	// ?speed=slow|fast|ultra&size=small|large picks them from the address.
	import CodeCanvas from '#lib/lumen/CodeCanvas.svelte';
	import SpeedControl from '#lib/lumen/SpeedControl.svelte';
	import { fps, measureRefresh } from '#lib/lumen/plan.ts';
	import { isSpeed, type Speed } from '#lib/lumen/speed.ts';
	import { onMount } from 'svelte';

	const SMALL = new TextEncoder().encode(
		JSON.stringify({
			airkeys: 1,
			type: 'sign',
			id: 'camera-test',
			network: 'evm',
			chainId: 8453,
			from: { index: 0, address: '0xF23521DE6e2B111B384c1308b3c59Acc7Bf5e158' },
			txs: [
				{
					to: { address: '0x000000000000000000000000000000000000dEaD' },
					amount: '25000000',
					token: {
						address: '0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913',
						symbol: 'USDC',
						decimals: 6
					},
					nonce: 4,
					gas: 90000,
					maxFeePerGas: '2000000000',
					maxPriorityFeePerGas: '1000000'
				},
				{
					to: { index: 1 },
					amount: '300000000000000000',
					nonce: 5,
					gas: 21000,
					maxFeePerGas: '2000000000',
					maxPriorityFeePerGas: '2000000000'
				}
			]
		})
	);
	// random bytes do not compress: 200 kB on the wire (xorshift, the same every time)
	const LARGE = (() => {
		const b = new Uint8Array(200_000);
		let x = 0x2545f491;
		for (let i = 0; i < b.length; i++) {
			x ^= x << 13;
			x ^= x >>> 17;
			x ^= x << 5;
			b[i] = x & 255;
		}
		return b;
	})();

	const params = new URLSearchParams(location.search);
	let speed = $state<Speed>(isSpeed(params.get('speed')) ? (params.get('speed') as Speed) : 'fast');
	let size = $state<'small' | 'large'>(params.get('size') === 'large' ? 'large' : 'small');
	let refresh = $state(60);
	let grid = $state('');
	let perFrame = $state(0);
	let area = $state('');
	const data = $derived(size === 'small' ? SMALL : LARGE);

	onMount(() => {
		measureRefresh().then((hz) => (refresh = hz));
		// the grid and bytes a frame, as the code canvas laid them out
		const timer = setInterval(() => {
			const c = document.querySelector<HTMLCanvasElement>('.area canvas');
			grid = c?.dataset.grid ?? '';
			perFrame = Number(c?.dataset.bytes ?? 0);
			area = `${innerWidth}×${innerHeight}`;
		}, 250);
		const key = (e: KeyboardEvent) => {
			if (e.key === '1') speed = 'slow';
			else if (e.key === '2') speed = 'fast';
			else if (e.key === '3') speed = 'ultra';
			else if (e.key === 's') size = 'small';
			else if (e.key === 'l') size = 'large';
		};
		addEventListener('keydown', key);
		return () => (clearInterval(timer), removeEventListener('keydown', key));
	});
	$effect(() => {
		history.replaceState(null, '', `?speed=${speed}&size=${size}`);
	});
</script>

<div class="showing">
	<p class="lead">
		<b>{speed}</b> · grid {grid || '…'} · {fps(speed, refresh).toFixed(0)} fps ({refresh.toFixed(0)} Hz)
		· {size === 'small' ? 'request' : 'large'}, {data.length.toLocaleString()} B{perFrame
			? `, ~${Math.ceil(data.length / perFrame)} frame(s) at ${perFrame.toLocaleString()} B`
			: ''} · window {area}
	</p>
	<div class="area">
		<CodeCanvas {data} name={size === 'small' ? 'airkeys-sign.json' : 'camera-test.bin'} {speed} />
	</div>
	<div class="bar">
		<SpeedControl bind:speed />
		<button class:on={size === 'small'} onclick={() => (size = 'small')}>Request</button>
		<button class:on={size === 'large'} onclick={() => (size = 'large')}>200 kB</button>
	</div>
</div>

<style>
	/* as the Send screen's request (Send.svelte) */
	.showing {
		position: fixed;
		inset: 0;
		z-index: 10;
		display: flex;
		flex-direction: column;
		background: var(--bg);
	}
	.lead {
		margin: 0;
		padding: 8px 16px;
		font-size: 14px;
		line-height: 20px;
		color: var(--dim);
		text-align: center;
	}
	.area {
		position: relative;
		flex: 1;
		min-height: 0;
	}
	.bar {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: center;
		gap: 8px;
		padding: 8px 12px max(8px, env(safe-area-inset-bottom));
	}
	.bar button {
		padding: 10px 14px;
		white-space: nowrap;
	}
	.bar button.on {
		border-color: var(--lamp);
	}
</style>
