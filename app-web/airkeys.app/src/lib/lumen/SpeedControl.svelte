<script lang="ts">
	// The three speeds a code plays at (plan.ts), side by side; the choice is kept in this browser.
	import { t } from '#lib/i18n/index.svelte.ts';
	import { setCodeSpeed } from '#lib/state.svelte.ts';
	import { SPEEDS, type Speed } from './speed.ts';

	let { speed = $bindable() }: { speed: Speed } = $props();
	const name = (s: Speed) => ({ slow: t.code.slow, fast: t.code.fast, ultra: t.code.ultra })[s];
	const note = (s: Speed) =>
		({ slow: t.code.slowNote, fast: t.code.fastNote, ultra: t.code.ultraNote })[s];
</script>

<div class="speeds" role="group" aria-label={t.code.speed}>
	{#each SPEEDS as s (s)}
		<button
			class:on={speed === s}
			aria-pressed={speed === s}
			title={note(s)}
			onclick={() => {
				speed = s;
				setCodeSpeed(s);
			}}>{name(s)}</button
		>
	{/each}
</div>

<style>
	.speeds {
		display: flex;
		padding: 3px;
		border-radius: 12px;
		background: var(--surface);
		border: 1px solid var(--stroke);
	}
	.speeds button {
		padding: 7px 14px;
		border: 0;
		border-radius: 9px;
		background: none;
		color: var(--dim);
		font-size: 14px;
		font-weight: 600;
		white-space: nowrap;
	}
	@media (max-width: 520px) {
		.speeds button {
			padding: 7px 10px;
		}
	}
	.speeds button.on {
		background: var(--raised);
		color: var(--lamp);
	}
</style>
